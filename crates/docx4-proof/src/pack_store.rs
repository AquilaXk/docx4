// SPDX-License-Identifier: MIT OR Apache-2.0
//! Bounded `256 MiB` LRU `LanguagePackStore` resolving BCP-47 locales (`en-US`, `ko-KR`, etc.)
//! from external Hunspell `.aff`/`.dic` directories (`DOCX4_DICT_DIR` / `CRAFT_I18N_DIR`) or embedded packs.

use crate::affix::HunspellDictionary;
use crate::embedded_en_us::{unpack_embedded_en_us_dic, EMBEDDED_EN_US_AFF};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const DEFAULT_PACK_BUDGET_BYTES: usize = 256 * 1024 * 1024;

pub struct LanguagePackStore {
    max_bytes: usize,
    used_bytes: usize,
    search_dirs: Vec<PathBuf>,
    packs: HashMap<String, (Arc<HunspellDictionary>, usize, u64)>,
    clock: u64,
}

impl Default for LanguagePackStore {
    fn default() -> Self {
        Self::new(DEFAULT_PACK_BUDGET_BYTES)
    }
}

impl LanguagePackStore {
    pub fn new(max_bytes: usize) -> Self {
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut dirs = Vec::new();
        #[cfg(not(target_arch = "wasm32"))]
        for env_key in ["DOCX4_DICT_DIR", "CRAFT_I18N_DIR", "HUNSPELL_PATH"] {
            if let Ok(val) = std::env::var(env_key) {
                for p in val.split(':') {
                    if !p.trim().is_empty() {
                        dirs.push(PathBuf::from(p.trim()));
                    }
                }
            }
        }
        let mut store = Self {
            max_bytes: max_bytes.max(1024 * 1024),
            used_bytes: 0,
            search_dirs: dirs,
            packs: HashMap::new(),
            clock: 0,
        };
        store.load_embedded_en_us();
        store
    }

    pub fn add_search_dir<P: AsRef<Path>>(&mut self, dir: P) {
        self.search_dirs.push(dir.as_ref().to_path_buf());
    }

    pub fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    pub fn loaded_locales(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.packs.keys().cloned().collect();
        keys.sort();
        keys
    }

    fn load_embedded_en_us(&mut self) {
        static SHARED_EN_US: Mutex<Option<Arc<HunspellDictionary>>> = Mutex::new(None);
        let dict = {
            let mut guard = SHARED_EN_US.lock().unwrap_or_else(|e| e.into_inner());
            match &*guard {
                Some(existing) => Arc::clone(existing),
                None => {
                    let dic = unpack_embedded_en_us_dic();
                    let parsed = Arc::new(HunspellDictionary::parse(EMBEDDED_EN_US_AFF, &dic));
                    *guard = Some(Arc::clone(&parsed));
                    parsed
                }
            }
        };
        let approx = EMBEDDED_EN_US_AFF.len() + 380_000;
        self.insert_pack("en_us".to_string(), dict, approx);
    }

    pub fn register_pack(
        &mut self,
        bcp47_or_tag: &str,
        aff_text: &str,
        dic_text: &str,
    ) -> Arc<HunspellDictionary> {
        let key = normalize_locale_key(bcp47_or_tag);
        let approx = (aff_text.len() + dic_text.len() * 3).max(4096);
        let dict = Arc::new(HunspellDictionary::parse(aff_text, dic_text));
        self.insert_pack(key, Arc::clone(&dict), approx);
        dict
    }

    pub fn get_or_load(&mut self, bcp47_or_tag: &str) -> Option<Arc<HunspellDictionary>> {
        let key = normalize_locale_key(bcp47_or_tag);
        self.clock += 1;
        if let Some((arc, _, stamp)) = self.packs.get_mut(&key) {
            *stamp = self.clock;
            return Some(Arc::clone(arc));
        }
        if key.starts_with("en") {
            if let Some((arc, _, stamp)) = self.packs.get_mut("en_us") {
                *stamp = self.clock;
                return Some(Arc::clone(arc));
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let candidates = candidate_dict_basenames(&key);
            for dir in self.search_dirs.clone() {
                for base in &candidates {
                    let aff_p = dir.join(format!("{}.aff", base));
                    let dic_p = dir.join(format!("{}.dic", base));
                    if aff_p.exists() && dic_p.exists() {
                        if let (Ok(aff), Ok(dic)) = (
                            std::fs::read_to_string(&aff_p),
                            std::fs::read_to_string(&dic_p),
                        ) {
                            return Some(self.register_pack(&key, &aff, &dic));
                        }
                    }
                }
            }
        }
        None
    }

    fn insert_pack(&mut self, key: String, dict: Arc<HunspellDictionary>, byte_cost: usize) {
        if let Some((_, old_sz, _)) = self.packs.remove(&key) {
            self.used_bytes = self.used_bytes.saturating_sub(old_sz);
        }
        while self.used_bytes.saturating_add(byte_cost) > self.max_bytes && self.packs.len() > 1 {
            let victim = self
                .packs
                .iter()
                .filter(|(k, _)| k.as_str() != "en_us")
                .min_by_key(|(_, (_, _, ts))| *ts)
                .map(|(k, _)| k.clone());
            match victim {
                Some(vk) => {
                    if let Some((_, sz, _)) = self.packs.remove(&vk) {
                        self.used_bytes = self.used_bytes.saturating_sub(sz);
                    }
                }
                None => break,
            }
        }
        self.clock += 1;
        self.used_bytes = self.used_bytes.saturating_add(byte_cost);
        self.packs.insert(key, (dict, byte_cost, self.clock));
    }
}

pub fn normalize_locale_key(tag: &str) -> String {
    tag.trim().replace('-', "_").to_ascii_lowercase()
}

#[cfg(not(target_arch = "wasm32"))]
fn candidate_dict_basenames(norm_key: &str) -> Vec<String> {
    let mut out = vec![norm_key.to_string()];
    if let Some((lang, reg)) = norm_key.split_once('_') {
        out.push(format!("{}_{}", lang, reg.to_ascii_uppercase()));
        out.push(lang.to_string());
    }
    out
}
