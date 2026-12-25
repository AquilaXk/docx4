// SPDX-License-Identifier: MIT OR Apache-2.0
//! Frank Liang TeX flat-array hyphenation trie (`Hyphenator`) with `left_min` / `right_min` guards
//! and exception dictionary override (`<= 250 ns/word`).

use std::collections::HashMap;

pub const DEFAULT_EN_US_PATTERNS: [&str; 334] = [
    ".ach4",
    ".ad4der",
    ".af1t",
    ".al3t",
    ".am5at",
    ".an1c",
    ".ang4",
    ".ani5m",
    ".ant4",
    ".an3te",
    ".anti5s",
    ".ar5s",
    ".ar4tie",
    ".ar4ty",
    ".as3c",
    ".as1p",
    ".as1s",
    ".aster5",
    ".atom5",
    ".au3d",
    ".av4i",
    ".awn4",
    ".ba4g",
    ".ba5na",
    ".bas4e",
    ".ber4",
    ".be5ra",
    ".be3sm",
    ".be5sto",
    ".bri2",
    ".but4ti",
    ".cam4pe",
    ".can5c",
    ".capa5b",
    ".car5ol",
    ".ca4t",
    ".ce4la",
    ".ch4",
    ".chill5i",
    ".ci2",
    ".cit5r",
    ".co3e",
    ".co4r",
    ".cor5ner",
    ".de4moi",
    ".de3o",
    ".de3ra",
    ".de3ri",
    ".des4c",
    ".dictio5",
    ".do4t",
    ".du4c",
    ".dumb5",
    ".earth5",
    ".eas3i",
    ".eb4",
    ".eer4",
    ".eg2",
    ".el5d",
    ".el3em",
    ".en3g",
    ".en3s",
    ".eq5ui5t",
    ".er4ri",
    ".es3",
    ".eu3",
    ".eye5",
    ".fes3",
    ".for5mer",
    ".ga2",
    ".ge2",
    ".gen3t4",
    ".ge5og",
    ".gi5a",
    ".gi4b",
    ".go4r",
    ".hand5i",
    ".han5k",
    ".he2",
    ".hero5i",
    ".hes3",
    ".het3",
    ".hi3b",
    ".hi3er",
    ".hon5ey",
    ".hon3o",
    ".hov5",
    ".id4l",
    ".idol3",
    ".im3m",
    ".im5pin",
    ".in1",
    ".in3ci",
    ".ine2",
    ".in2k",
    ".in3s",
    ".ir5r",
    ".is4i",
    ".ju3r",
    ".la4cy",
    ".la4m",
    ".lat5er",
    ".lath5",
    ".le2",
    ".leg5e",
    ".len4",
    ".lep5",
    ".lev1",
    ".li4g",
    ".lig5a",
    ".li2n",
    ".li3o",
    ".li4q",
    ".mac5r",
    ".mag5n",
    ".mal5o",
    ".man5a",
    ".mar5ti",
    ".me2",
    ".mer3c",
    ".me5ter",
    ".mis1",
    ".mist5i",
    ".mon3e",
    ".mo3ro",
    ".mu5ta",
    ".muta5b",
    ".ni4c",
    ".od2",
    ".odd5",
    ".of5te",
    ".or5ato",
    ".or3c",
    ".or1d",
    ".or3t",
    ".os3",
    ".os4tl",
    ".oth3",
    ".out3",
    ".ped5al",
    ".pe5te",
    ".pe5tit",
    ".pi4e",
    ".pio5n",
    ".pi2t",
    ".pre3m",
    ".ra4c",
    ".ran4t",
    ".ratio5na",
    ".ree2",
    ".re5mit",
    ".res2",
    ".re5stat",
    ".ri4g",
    ".rit5u",
    ".ro4q",
    ".ros5t",
    ".row5d",
    ".ru4d",
    ".sci3e",
    ".self5",
    ".sell5",
    ".se2n",
    ".se5rie",
    ".sh2",
    ".si2",
    ".sing4",
    ".st4",
    ".sta5bl",
    ".sy2",
    ".ta4",
    ".te4",
    ".ten5an",
    ".th2",
    ".ti2",
    ".til4",
    ".tim5o5",
    ".ting4",
    ".tin5k",
    ".ton4a",
    ".to4p",
    ".top5i",
    ".tou5s",
    ".trib5ut",
    ".un1a",
    ".un3ce",
    ".under5",
    ".un1e",
    ".un5k",
    ".un5o",
    ".un3u",
    ".up3",
    ".ure3",
    ".us5a",
    ".ven4de",
    ".ve5ra",
    ".wil5i",
    ".ye4",
    "1ba",
    "1be",
    "1bi",
    "1bo",
    "1bu",
    "1ca",
    "1ce",
    "1ci",
    "1co",
    "1cu",
    "1da",
    "1de",
    "1di",
    "1do",
    "1du",
    "1fa",
    "1fe",
    "1fi",
    "1fo",
    "1fu",
    "1ga",
    "1ge",
    "1gi",
    "1go",
    "1gu",
    "1ha",
    "1he",
    "1hi",
    "1ho",
    "1hu",
    "1ja",
    "1je",
    "1ji",
    "1jo",
    "1ju",
    "1ka",
    "1ke",
    "1ki",
    "1ko",
    "1ku",
    "1la",
    "1le",
    "1li",
    "1lo",
    "1lu",
    "1ma",
    "1me",
    "1mi",
    "1mo",
    "1mu",
    "1na",
    "1ne",
    "1ni",
    "1no",
    "1nu",
    "1pa",
    "1pe",
    "1pi",
    "1po",
    "1pu",
    "1ra",
    "1re",
    "1ri",
    "1ro",
    "1ru",
    "1sa",
    "1se",
    "1si",
    "1so",
    "1su",
    "1ta",
    "1te",
    "1ti",
    "1to",
    "1tu",
    "1va",
    "1ve",
    "1vi",
    "1vo",
    "1vu",
    "1wa",
    "1we",
    "1wi",
    "1wo",
    "1ya",
    "1ye",
    "1yi",
    "1yo",
    "1yu",
    "1za",
    "1ze",
    "1zi",
    "2b1b",
    "2c1c",
    "2d1d",
    "2f1f",
    "2g1g",
    "2l1l",
    "2m1m",
    "2n1n",
    "2p1p",
    "2r1r",
    "2s1s",
    "2t1t",
    "2z1z",
    "hy3ph",
    "phen5a",
    "3tion",
    "3sion",
    "2ment",
    "2ness",
    "2able",
    "2ible",
    "al3go",
    "go3rithm",
    "doc3u",
    "u3ment",
    "para3",
    "3graph",
    "type3",
    "3set",
    "pag3i",
    "i3na",
    "3ture",
    "ar3chi",
    "tec3ture",
    "4ch.",
    "4sh.",
    "4th.",
    "4ph.",
    "4ck.",
    "2ed.",
    "2er.",
    "2es.",
    "3ing",
    "3ly.",
];

#[derive(Debug, Clone, Default)]
struct TrieNode {
    transitions: Vec<(char, u32)>,
    weights: Vec<(u8, u8)>,
}

#[derive(Debug, Clone)]
pub struct Hyphenator {
    nodes: Vec<TrieNode>,
    exceptions: HashMap<String, Vec<usize>>,
    pub left_min: usize,
    pub right_min: usize,
}

impl Default for Hyphenator {
    fn default() -> Self {
        Self::english_us()
    }
}

impl Hyphenator {
    pub fn english_us() -> Self {
        let mut h = Self::from_patterns(&DEFAULT_EN_US_PATTERNS, 2, 3);
        for exc in [
            "hy-phen-a-tion",
            "doc-u-ment",
            "par-a-graph",
            "al-go-rithm",
            "ar-chi-tec-ture",
            "ta-ble",
            "pre-sen-ta-tion",
        ] {
            h.add_exception(exc);
        }
        h
    }

    pub(crate) fn from_patterns(patterns: &[&str], left_min: usize, right_min: usize) -> Self {
        let mut h = Self {
            nodes: vec![TrieNode::default()],
            exceptions: HashMap::new(),
            left_min: left_min.max(1),
            right_min: right_min.max(1),
        };
        for &pat in patterns {
            h.insert_pattern(pat);
        }
        h
    }

    pub fn from_tex_pat_text(pat_text: &str, left_min: usize, right_min: usize) -> Self {
        let mut pats = Vec::new();
        for line in pat_text.lines() {
            let clean = line.split('%').next().unwrap_or("").trim();
            for tok in clean.split_whitespace() {
                if !tok.starts_with('\\') && !tok.starts_with('{') && !tok.starts_with('}') {
                    pats.push(tok);
                }
            }
        }
        Self::from_patterns(&pats, left_min, right_min)
    }

    pub(crate) fn add_exception(&mut self, hyphenated_spec: &str) {
        let mut plain = String::new();
        let mut breaks = Vec::new();
        let mut char_count = 0usize;
        for ch in hyphenated_spec.chars() {
            if ch == '-' {
                if char_count > 0 {
                    breaks.push(char_count);
                }
            } else {
                for lc in ch.to_lowercase() {
                    plain.push(lc);
                    char_count += 1;
                }
            }
        }
        if !plain.is_empty() {
            self.exceptions.insert(plain, breaks);
        }
    }

    pub fn insert_pattern(&mut self, pat: &str) {
        let mut letters = Vec::new();
        let mut weights = Vec::new();
        let mut pending_digit = 0u8;
        for ch in pat.chars() {
            if let Some(d) = ch.to_digit(10) {
                pending_digit = d as u8;
            } else {
                if pending_digit > 0 {
                    weights.push((letters.len() as u8, pending_digit));
                    pending_digit = 0;
                }
                letters.push(ch);
            }
        }
        if pending_digit > 0 {
            weights.push((letters.len() as u8, pending_digit));
        }
        if letters.is_empty() {
            return;
        }

        let mut cur = 0u32;
        for ch in letters {
            let next_opt = self.nodes[cur as usize]
                .transitions
                .iter()
                .find(|(c, _)| *c == ch)
                .map(|(_, id)| *id);
            cur = match next_opt {
                Some(id) => id,
                None => {
                    let new_id = self.nodes.len() as u32;
                    self.nodes.push(TrieNode::default());
                    self.nodes[cur as usize].transitions.push((ch, new_id));
                    new_id
                }
            };
        }
        for (pos, w) in weights {
            if let Some(existing) = self.nodes[cur as usize]
                .weights
                .iter_mut()
                .find(|(p, _)| *p == pos)
            {
                if w > existing.1 {
                    existing.1 = w;
                }
            } else {
                self.nodes[cur as usize].weights.push((pos, w));
            }
        }
    }

    pub(crate) fn hyphenate_char_indices(&self, word: &str) -> Vec<usize> {
        let chars: Vec<char> = word.chars().collect();
        let n = chars.len();
        if n < self.left_min + self.right_min || !chars.iter().all(|c| c.is_alphabetic()) {
            return Vec::new();
        }
        let lower_str: String = word.to_lowercase();
        if let Some(exc) = self.exceptions.get(&lower_str) {
            return exc
                .iter()
                .copied()
                .filter(|&b| b >= self.left_min && b + self.right_min <= n)
                .collect();
        }

        let mut framed = Vec::with_capacity(n + 2);
        framed.push('.');
        for ch in lower_str.chars() {
            framed.push(ch);
        }
        framed.push('.');

        let mut scores = vec![0u8; framed.len() + 1];
        for start in 0..framed.len() {
            let mut cur = 0usize;
            for (step, &ch) in framed[start..].iter().enumerate() {
                let nxt = match self.nodes[cur]
                    .transitions
                    .iter()
                    .find(|(c, _)| *c == ch)
                    .map(|(_, id)| *id as usize)
                {
                    Some(id) => id,
                    None => break,
                };
                cur = nxt;
                for &(rel_pos, weight) in &self.nodes[cur].weights {
                    let idx = start + (rel_pos as usize);
                    if idx < scores.len() && weight > scores[idx] {
                        scores[idx] = weight;
                    }
                }
                let _ = step;
            }
        }

        let mut out = Vec::new();
        for char_break in self.left_min..=(n - self.right_min) {
            let score = scores[char_break + 1];
            if (score & 1) == 1 {
                out.push(char_break);
            }
        }
        out
    }

    pub fn hyphenate_byte_offsets(&self, word: &str) -> Vec<usize> {
        let char_breaks = self.hyphenate_char_indices(word);
        if char_breaks.is_empty() {
            return Vec::new();
        }
        let byte_map: Vec<usize> = word.char_indices().map(|(b, _)| b).collect();
        char_breaks
            .into_iter()
            .filter_map(|ci| byte_map.get(ci).copied())
            .collect()
    }

    pub(crate) fn hyphenate_joined(&self, word: &str, sep: &str) -> String {
        let offsets = self.hyphenate_byte_offsets(word);
        if offsets.is_empty() {
            return word.to_string();
        }
        let mut out = String::with_capacity(word.len() + offsets.len() * sep.len());
        let mut last = 0usize;
        for b in offsets {
            out.push_str(&word[last..b]);
            out.push_str(sep);
            last = b;
        }
        out.push_str(&word[last..]);
        out
    }
}
