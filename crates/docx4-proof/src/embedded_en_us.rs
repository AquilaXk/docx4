// SPDX-License-Identifier: MIT OR Apache-2.0
// Embedded English dictionary derived from SCOWL (Spell Checker Oriented Word Lists):
// Copyright 2000-2011 by Kevin Atkinson.
//! Permissive SCOWL `en_US` affix grammar and A..Z morphological stem table (`12223` stems).

pub const EMBEDDED_EN_US_AFF: &str = r##"SET UTF-8
TRY esiaénrtolcdugmfphbyvkw-'.zqjxSNRTLCGDMFPHBEAUYOIVKWóöâôZQJXÅçèîêàïüäñ
ICONV 1
ICONV ’ '
NOSUGGEST !

# ordinal numbers
COMPOUNDMIN 1
# only in compounds: 1th, 2th, 3th
ONLYINCOMPOUND c
# compound rules:
# 1. [0-9]*1[0-9]th (10th, 11th, 12th, 56714th, etc.)
# 2. [0-9]*[02-9](1st|2nd|3rd|[4-9]th) (21st, 22nd, 123rd, 1234th, etc.)
COMPOUNDRULE 2
COMPOUNDRULE n*1t
COMPOUNDRULE n*mp
WORDCHARS 0123456789’

PFX A Y 1
PFX A   0     re         .

PFX I Y 1
PFX I   0     in         .

PFX U Y 1
PFX U   0     un         .

PFX C Y 1
PFX C   0     de          .

PFX E Y 1
PFX E   0     dis         .

PFX F Y 1
PFX F   0     con         .

PFX K Y 1
PFX K   0     pro         .

SFX V N 2
SFX V   e     ive        e
SFX V   0     ive        [^e]

SFX N Y 3
SFX N   e     ion        e
SFX N   y     ication    y 
SFX N   0     en         [^ey] 

SFX X Y 3
SFX X   e     ions       e
SFX X   y     ications   y
SFX X   0     ens        [^ey]

SFX H N 2
SFX H   y     ieth       y
SFX H   0     th         [^y] 

SFX Y Y 1
SFX Y   0     ly         .

SFX G Y 2
SFX G   e     ing        e
SFX G   0     ing        [^e] 

SFX J Y 2
SFX J   e     ings       e
SFX J   0     ings       [^e]

SFX D Y 4
SFX D   0     d          e
SFX D   y     ied        [^aeiou]y
SFX D   0     ed         [^ey]
SFX D   0     ed         [aeiou]y

SFX T N 4
SFX T   0     st         e
SFX T   y     iest       [^aeiou]y
SFX T   0     est        [aeiou]y
SFX T   0     est        [^ey]

SFX R Y 4
SFX R   0     r          e
SFX R   y     ier        [^aeiou]y
SFX R   0     er         [aeiou]y
SFX R   0     er         [^ey]

SFX Z Y 4
SFX Z   0     rs         e
SFX Z   y     iers       [^aeiou]y
SFX Z   0     ers        [aeiou]y
SFX Z   0     ers        [^ey]

SFX S Y 4
SFX S   y     ies        [^aeiou]y
SFX S   0     s          [aeiou]y
SFX S   0     es         [sxzh]
SFX S   0     s          [^sxzhy]

SFX P Y 3
SFX P   y     iness      [^aeiou]y
SFX P   0     ness       [aeiou]y
SFX P   0     ness       [^y]

SFX M Y 1
SFX M   0     's         .

SFX B Y 3
SFX B   0     able       [^aeiou]
SFX B   0     able       ee
SFX B   e     able       [^aeiou]e

SFX L Y 1
SFX L   0     ment       .

REP 90
REP a ei
REP ei a
REP a ey
REP ey a
REP ai ie
REP ie ai
REP alot a_lot
REP are air
REP are ear
REP are eir
REP air are
REP air ere
REP ere air
REP ere ear
REP ere eir
REP ear are
REP ear air
REP ear ere
REP eir are
REP eir ere
REP ch te
REP te ch
REP ch ti
REP ti ch
REP ch tu
REP tu ch
REP ch s
REP s ch
REP ch k
REP k ch
REP f ph
REP ph f
REP gh f
REP f gh
REP i igh
REP igh i
REP i uy
REP uy i
REP i ee
REP ee i
REP j di
REP di j
REP j gg
REP gg j
REP j ge
REP ge j
REP s ti
REP ti s
REP s ci
REP ci s
REP k cc
REP cc k
REP k qu
REP qu k
REP kw qu
REP o eau
REP eau o
REP o ew
REP ew o
REP oo ew
REP ew oo
REP ew ui
REP ui ew
REP oo ui
REP ui oo
REP ew u
REP u ew
REP oo u
REP u oo
REP u oe
REP oe u
REP u ieu
REP ieu u
REP ue ew
REP ew ue
REP uff ough
REP oo ieu
REP ieu oo
REP ier ear
REP ear ier
REP ear air
REP air ear
REP w qu
REP qu w
REP z ss
REP ss z
REP shun tion
REP shun sion
REP shun cion
REP size cise
"##;

pub const EMBEDDED_EN_US_HEADER_COUNT: &str = "12223";
pub const EMBEDDED_EN_US_PACKED_STEMS: &str = r##"aalii|ab/SDY|aback|abamp/S|abashed/UY|abatement/M|abb|abbe/SM|abbr|abdication/M|abdominous|abductee/MS|abelmosk/S|aberration/MS|abetment/S|abeyance/M
abhor/S|abhorrer/S|abiding/Y|abirritant|abjectness/M|abjurer/M|ablative/MS|ableism/S|ablution/SM|abnegator/S|aboard|abomasa|abominate/DSGNX|aboriginal/MYS|aborticide/S|abortive/Y
above/M|abrasion/MS|abreact/SGD|abridge/DRSZG|abrogate/XGNDS|abruption/S|abscind|abscond/ZGSDR|absent/DYSG|absonant|absorbed/U|absorber/S|absorptive|abstainer/M|abstergent|abstracted/YP
absurdity/SM|abundance/SM|abuser/MS|abutilon|abutter/S|abwatt/S|abyss/MS|academe/M|acaleph|acariases|acaroid|accede/GDS|accentor/S|accept/DRSBG|acceptance/SM|acceptor/S
accessibly/I|accident/MS|acclimate/DSGN|accompany/DSG|accordance/M|account/MDSBG|accretion/M|accrue/GDS|accursed/YP|accusative/MS|accuser/M|ace/DSMG|acerate|acescent|acetamide/S|acetic
acetonic|acetyl/S|acetylide|achieve/BLZGDRS|achoo/M|acicular|acidic|acidity/M|acidotic|acidulous|acini|acne/DM|acorn/MS|acoustical/Y|acquaint/AGSD|acquiesce/DSG
acquit/S|acquitting|acridine|acrobatic/S|acrodont/S|acrolith|acronym/MS|acrophobia/M|across|acrylamide|actin/S|actinic|actinium/M|actinology|actinopod|action/ASM
activate/ICANGSD|activism/M|actress/MS|actualize/GDS|actuate/GNDS|acuity/M|acumen/M|acyclic|adactylous|adamance/S|adamsite|adaptation/MS|adaption/S|add/SDRBZG|addendum/M|additament
additivity|addlepated|addressed/U|adducible|ademption|adenoma/S|adeptness/M|adermin|adherent/SM|adhibit|adipocere|adj|adjective/MS|adjudicate/GNVXDS|adjunct/MSV|adjure/GDS
adjuster/SM|adjuvant/S|admen|admirably|admire/BZGDRS|admissible/P|admissive|admitting/A|adnate|adolescent/SM|adoptable|adoptive/Y|adore/BZGDRS|adorned/U|adrift|adsorption/SM
adulation/M|adulterant/MS|adulterous|adumbrate/GNVDS|advance/LDRSMG|advection/S|adventure/DRSMZG|adverb/SM|adversary/SM|adversity/SM|advertise/LZGDRS|advisable/IU|advisee/S|advisory/SM|advocator|adynamia/S
aecia|aedile|aeolian|aerial/SMY|aerify/NDSG|aerobatics/M|aerobics/M|aerodyne|aerography|aeromarine|aerometer|aeronautic/S|aeropause|aerophyte/S|aerospace/M|aesthete/MS
aesthetics/M|afebrile|affair/MS|affectless/P|affiance/GDS|affinity/SM|affix/GMDS|affliction/SM|afflux|affordably|affray/MS|affront/GMDS|aficionado/MS|aflatoxin|afore|aforetime
afresh|afterdeck/S|afterguard|afterlives|aftermost|aftertaste/SM|afterword/MS|aga|agama/S|agaric/S|agcy|ageist/SM|agenda/SM|agential|aggie|aggrade/GDS
aggregated/E|aggression/SM|aggrieve/DSLG|aghast|agio/S|agitate/XGNDS|agitator/MS|agley|agma|agnatic|agone|agonize/GDS|agorae|agouti/S|agreeing/E|aguish
ahead|ai/S|aiglet/S|aileron/SM|aim/SMDG|airbase/SM|airbrush/MDSG|airdrome/S|airfare/SM|airframe/S|airhead/SM|airless/P|airlike|airmail/GSMD|airplane/MS|airscrew/S
airstrike/MS|airtime/M|airwoman|airy/PTR|aitchbone/S|akene|ala/S|alacrity/M|alar|alarmist/SM|alba|albedo|albertype|albite/S|albumin/M|alcaic/S
alchemic|alchemy/M|alderman/M|aldol/S|ale/SM|alee|aleph|alertness/M|alewife/M|alexia/S|alfilaria/S|alga/M|algebra/SM|algesia|algin/S|algology
algorism/S|alias/GMDS|alidade|alienage/S|alienee|aliform|aligner/MS|aliment/MDSG|aliped|aliunde|alizarin/S|alkalies|alkalinity/M|alkaloid/SM|alkane/S|alkyd/MS
all/MP|allargando|allegation/MS|allegiance/MS|allegorize/GDS|allele/MS|allergen/SM|alleviate/DSXGNV|alleyway/SM|allied/U|allocate/ADSGN|allocator/S|allodium|allomerism/S|allopath|allopatric
alloplasm|allotropic|allottee|allow/EGDS|allowed/Y|allude/GDS|allusion/SM|alluvion/S|almanac/SM|almightily|almonry|almshouse/MS|almuce|aloft|aloneness/S|aloof/PY
alow|alpenhorn|alphabet/SM|alphosis|alright|altarpiece/SM|alterable/IU|altercate/XGNDS|alternate/DSMYGNVX|althorn|altimetry|altogether|altruism/M|aludel|aluminate|aluminous
alumni|alveolar/S|alvine|amadavat/S|amain|amandine|amaranth/M|amarelle/S|amass/LGDRS|amateurism/M|amatory|amazed/Y|amazonian|ambary|amberoid|ambit/S
ambivert|amblyopia/S|ambroid|ambry|ambulance/MS|ambulator|amebocyte|amen/B|amend/BLGDRS|amenity/SM|amentia/S|amesace|ami|amiably|amice/B|amidship/S
amine/S|amiss|amity/M|ammonal|ammoniacal|ammonite/S|amnesiac/MS|amnio|amnionic|amoebaean|among|amoralist/S|amorist/S|amorphism|amortize/DSLGB|amp/SMY
ampersand/MS|amphibian/MS|amphibolic|amphiboly|amphigory/S|amphioxus/S|amphora/M|ample/PTR|ampule/MS|amputation/M|amt|amused/Y|amygdalate|amyl|amyloid/S|amylopsin
anabantid|anabioses|anabolite|anaclitic|anaerobic|analecta|analgesia/M|analogize/GDS|analogy/SM|analysis/AM|analyzable|anamnesis|anapest/SM|anaphoric|anaplastic|anarchic
anasarca/S|anathema/SM|anatomist/SM|anatto|ancestry/SM|anchoress|anchormen|anchylose|ancillary/SM|andantino|andradite/S|androgenic|android/SM|anear|anecdote/MS|anelace
anemic|anemone/SM|anergy/S|anesthesia/M|anethole|anew|angel/MS|angelical/Y|anginal|angiosperm/SM|angler/M|anglophone/S|angriness/S|angularity/SM|anhinga/S|aniconic
aniline/M|anima/S|animalcule/SM|animalize/GDS|animations|anime/M|animosity/SM|ankerite|anklebone/MS|ankylose/DSG|anlace|annals/M|annelid/MS|annotator/MS|announcer/M|annual/MYS
annul/LS|annulet/S|annulment/SM|anode/MS|anoint/GDRLS|anomie|anonymous/Y|anorexia/M|anoxia/S|answerable/U|ant/SMDG|antagonist/SM|antalkali|antebellum|antecedent/SM|antennae
antepenult/S|antevert|anthemion|antheses|anthodium|anthophore|anthracite/M|anthrax/M|anthropol|anthurium/S|antiaging|antibaryon/S|antic/MS|anticked|anticlinal|antidotal
antigen/SM|antihero/M|antiknock/M|antilock|antilogy|antimasque|antimonous|antinode|antinovel|antipasti|antipathy/SM|antipodal/S|antipole|antiquity/SM|antitheft|antitragus
antitype/S|antiviral/MS|antiwar|antlion/S|antonymous|antrorse|anuria/S|anxiety/SM|anybody/SM|anyplace|anywhere/S|aorta/MS|apace|apartheid/M|apeman|aperiodic
aperture/SM|aphanite/S|aphelia|aphereses|aphid/MS|aphonic|apiarian|apiculate|apiece|aplanatic|aplite/S|apocrypha/M|apodal|apoenzyme/S|apograph|apologetic/S
apologize/GDS|apomict/S|apophthegm/S|apophysis|apoptosis|aposematic|apostasy/SM|apostil|apostolic|apothecary/SM|appalling/Y|apparently|appear/AESDG|appeased/U|appellant/SM|appellee
appendicle/S|appetite/SMV|applauder/M|applejack/M|applier/MS|appose/GDS|appraisees|apprehend/GDS|apprise/GDS|approved/U|approximal|apriorism|apsidal|apter|apteryx/S|apyretic
aquanaut/MS|aquarium/MS|aquatint/DGS|aquifer/SM|ar|araceous|aramid|arb/S|arbitrager/M|arboreal|arborvitae/SM|arcade/MGDS|arcature|archaic|archaistic|archer/M
archetypal|archicarp|archine/S|archiplasm|architrave/SM|archivolt|archoplasm|archway/SM|arcuate/N|ardor/MS|area/SM|areola/S|arete/S|argent/M|argentite/S|argol
argot/MS|arguer/M|aria/SM|ariel|arillode|arisen|aristocrat/SM|arkose|armadillo/SM|armband/MS|armhole/SM|armings|armlet/MS|armored/U|armpit/MS|armyworm/S
arousal/M|arpent/S|arraign/DGSL|arras/MS|arrears/M|arrestment|arrogant/Y|arrow/GMDS|arrowworm/S|arsenal/MS|arsenide|arsine/S|arsonist/SM|artel|arteriolar|artesian
arthritic/MS|arthropod/MS|articulacy/I|artifact/SM|artificial/PY|artist/MS|artistry/M|artwork/MS|arytenoid/S|asbestos/MS|ascarid|ascendant/SM|ascent/MS|ascetic/MS|ascidian/S|ascocarp/S
ascospore/S|ascus|asepsis|asexuality/M|ashlar/MGS|ashy/TR|ask/SDRZG|aslant|asomatous|aspartame/M|asperity/SM|asphalt/MDGS|asphodel/SM|aspirant/MS|aspirator/SM|asquint
assail/GBDRS|assassin/SM|assay/BZGMDRS|assemble/EADSG|assent/GMDRS|asserter|assessment/ASM|assiduous/PY|assigned/U|assignor/MS|assist/GVMDS|assize/MS|associate/EDSGNV|assonantal|assortment/MS|assumed/Y
assurance/ASM|assurer|aster/EMS|asterism/S|asthenia/S|asthma/M|astomatous|astraddle|astral/Y|astride|astrolabe/SM|astronaut/MS|astronomy/M|astylar|asylum/SM|at
ataraxia/S|atavist/SM|ataxic/MS|atelier/SM|atheist/MS|athematic|athwart|atiptoe|atlatl|atmometer/S|atomically|atomistic|atomy|atonality/M|atony/S|atrial
atrocious/PY|atrophy/DSMG|attaboy|attachment/AM|attain/ALGDS|attained/U|attar/M|attendant/SM|attenuant|attenuator/S|attestor|attitude/SM|attn|attract/SGVDB|atwitter|aubergine/S
auctorial|audacity/M|audibly/I|audio/MS|audiophile/SM|audiphone|auditor/MS|augend/S|augment/DRZGS|augur/GMDS|augustness/M|aulos|aural/Y|aurelia|auric|auriculate
aurist|aurous|auspex|austral|autarchy/S|auteur/M|authentic/IU|authoress/MS|authorize/AGDS|autistic|autocade|autochthon|autogamy/S|autogiro/S|autoicous|autolyzes
automatic/SM|autonomous/Y|autoplasty/S|autotomy/S|autoworker/MS|autunite|auxiliary/SM|avadavat/S|available/U|avdp|avenger/M|average/MYGDS|averring|avertible|aviary/SM|aviatrices
avidin|avigation|avocation/MS|avoidable/U|avoir|avowal/ESM|avuncular/Y|awake/GS|award/GMDS|awash|aweigh|awestruck|awfulness/M|awning/M|ax/MDSG|axial/Y
axillary|axiomatic|axle/MS|axseed/S|ayatollahs|azan|azine|azole|azotize|azygous|babassu/S|babe/SM|baboon/MS|babyhood/M|babysitter/MS|baccarat/M
bacciform|bachelor/SM|bacillus/M|backbeat|backbite/ZGRS|backboard/SM|backchat/S|backcourt|backdrop/MS|backfill|background/MRZS|backhander/M|backlash/MS|backlogged|backroom/S|backseat/SM
backsight|backslider/M|backstitch/GDS|backstory/S|backswept|backtrack/SDG|bact|bad/MYP|baddie/MS|badinage/M|badmen|badness/M|bag/SM|bagful/MS|baggie/M|baggy/PTRS
bagnio/S|baguio|bahadur|bailee/S|bailiwick/MS|bailsman/M|bait/SGMDR|baked/U|bakeshop/MS|balaclava/MS|balanced/A|balboa/SM|baldachin/S|baldhead/DS|baldy/S|baleful/PY
balky/RT|balladeer/MS|ballast/GSMD|ballcock/MS|ballgown/S|ballistics/M|balloon/SGMD|ballpark/MS|balls/DSG|ballyhoo/SMDG|balm/SM|balmy/RTP|balsa/MS|bamboo/SM|banality/SM|bandbox/MS
banderilla/S|bandit/SM|bandog|bandsaw/S|bandurria|bandy/DRSTG|baneful|bani|banister/SM|bankbook/SM|banking/M|bankruptcy/SM|banner/SM|bannock/MS|banquette/SM|banyan/SM
baptism/MS|baptize/ZGDRS|bar/ECUTS|barbarian/SM|barbarism/SM|barbarous/PY|barbel/SM|barberry/SM|barbican/S|barbitone/S|barbwire/M|barde|barefaced/Y|barelegged|barfly/SM|bargeboard
bargepole|barhopping|barit|barkentine|barm/SN|barn/SM|baronage/MS|baronetcy/SM|barony/SM|barrage/MGDS|barratry|barrelhead|barret|barring/ECU|barrow/SM|bartizan
barye/S|baryton|basaltic|bascule/S|baseboard/MS|baseline/MS|basement/CMS|bash/GMDRS|basicity|basidium|basilica/MS|basinal|basipetal|basketball/MS|basophil/S|basset/SM
basso/MS|bast/M|bastardy/M|bastinade/DS|batch/MDSG|bated/U|bathe/M|bathing/M|bathometer|baths|bathymetry/S|batik/MS|baton/MS|batt/XGDN|batter/JZGSMDR|batting/M
battlement/SMD|batty/RT|baudekin|bawcock|bawdry/S|bay/SMDG|bayonet/SMDG|bazar/S|bd|be/DHT|beachfront|bead/SGMD|beadroll|beagle/SM|beamy/RT|beanery
beanpole/MS|bearable/U|beard/MDGS|bearish/PY|bearwood/S|beat/SZGBMNRJ|beatific|beating/M|beaut/MS|beauty/SM|bebeerine|became|bechance/DSG|beckon/SGD|becquerel/S|bedazzle/GDSL
bedclothes/M|bedding/M|bedevil/LGDS|bedfellow/SM|bedimmed|bedlamite/S|bedouin|bedrabble|bedrock/SM|bedside/SM|bedspread/SM|bedtime/SM|beebread/M|beef/SGMD|beefcake/MS|beefwood/S
beekeeping/M|beeper/M|beestings|beetle/MGDS|befall/SGN|befitting/Y|befool/DGS|befoul/DGS|beg/S|begetter/S|beggarweed/S|begin/S|begone|begotten|beguile/DRSZGL|beguine/SM
behalves|beheld|behind/MS|behoof|bejewel/SDG|belaud|beleaguer/GSD|belie/DS|believable/U|believer/EUMS|bell/SGMD|bellbottom/D|belletrism|bellhop/SM|bellmen|belly/GDSM
bellyful/MS|beloved/SM|belt/USGD|belvedere/S|bemire/GDS|bemused/Y|benchmark/MSG|bendwise|benedict/S|benefice/DSM|benevolent/Y|benignancy/S|benjamin/S|bent/SM|bentwood/M|benzidine
benzofuran/S|bequeathal|bergamot/S|berkelium/M|bermudas|bertha|beryllium/M|beseem/DSG|beside/S|besmear/DSG|besotted|bespatter/GSD|bespoken|best/SGMD|bestialize/DSG|bestirring
bestrew/SDG|bestrode|beta/SM|betatron/S|bethink/SG|betimes|betray/DRZGS|betrothal/SM|better/MDGLS|betwixt|bevvy/S|bewray/DGS|bezel/MS|bf|bharal|biannulate
bibcock|biblical|bibliog|bibliotaph|bicameral|bicep/MS|bichromate/S|biconvex|bicycle/DRSMZG|bid/SMG|bidder/MS|bidentate|biennial/MYS|bifacial|bifid|bifocals/M
biforked|big/P|bigener|biggest|bighead/SM|bight/MS|bignonia|bigshot|bijouterie|biker/M|bilabiate|bilberry/S|bilestone|bilk/SZGDR|billboard/MS|billfold/SM
billiards/M|billow/GMDS|billycan/S|biltong/S|bimestrial|bimodal|bin/SM|binational|binder/MS|bindweed/M|bingle/S|binnacle/SM|binomial/SMY|bio/SM|biogeneses|biogenic
biographer/SM|biol|biology/M|biomass/M|biomedical|biomorph|bionomics|biopic/MS|bioscope/S|biospheric|biotite/S|biparietal|bipartite|bipedalism|biplane/MS|biracial
birch/GMDNS|birdbrain/SMD|birdie/MDS|birdman|birdtables|birl/SGD|birther/M|birthright/MS|birthwort/S|bisection/MS|bisexual/MYS|bishopric/SM|bissextile|bistoury|bit/CSMG|bitchiness/M
biter/M|bitstock/S|bittern/SM|bitters/M|bitumen/M|bivalve/SM|biweekly/SM|bkcy|blabbed|blabbing|blackberry/GSM|blackcap/S|blacken/DRG|blackguard/SMY|blackish|blacksmith/MG
blackthorn/SM|bladder/MS|blade/MGDS|blagging|blain/S|blameless/YP|blammo|blandish/DRSLG|blankbook|blare/MGDS|blasphemer/M|blastema/S|blastoderm/S|blastomere/S|blat/S|blather/SMDRG
blaubok|blazonry/S|bleacher/M|blear|bleat/GMDS|bleeding/M|blemished/U|blende/S|blessed/YP|blew|blimpish|blindfish|blindside/DSG|blink/ZGMDRS|blip/SM|blister/GMDS
blitheful/YP|blitz/GMDS|blk|blobbed|blockade/MZGDRS|blockhouse/MS|blogged|blokish|blondness/M|bloodily|bloodshed/M|bloodstock/M|bloodworm|bloomer/M|blooper/M|blotch/GMDS
blotting|blow/SZGMR|blowgun/MS|blowlamp/S|blowtorch/MS|blowzed|blubbery|blue/DRSPMTG|bluebird/MS|bluefish/MS|bluejacket/SM|bluepoint/MS|bluestone/S|blueweed/S|bluffness/M|blunt/PTGDRYS
blurred|blurt/GDS|blushing/UY|blustery|board/JZGMDRS|boarhound/S|boaster/M|boatbill/S|boating/M|boatsman|bobbed|bobbing|bobbysoxer/SM|bobsledded|bobsleighs|bocage
bodacious|bodgie|bodiless|bodyboard/R|bodyguard/MS|boffin/S|bogbean/S|boggart|boggy/TR|bogosity|bogymen|bohunk|boldness/M|boletus|boliviano/S|bollocking/S
bologna/M|bolster/GMDS|bolthole/S|bomb/SJZGMDR|bombproof|bombycid/S|bond/SGMD|bondmaid/S|bondsman/M|bondswomen|boneblack|boneless|boneshaker/S|bongo/MS|bonk/SZGD|bontebok
boo/SMDHG|booger/S|boogieing|bookbinder/SM|bookcraft|booking/M|booklet/MS|bookman|bookrack|bookstand|boolean|boomkin|boorish/PY|boosterism|bootee/MS|bootjack/S
bootlegger/MS|bootstrap/MS|booze/MZGDRS|bopped|bora|borderland/MS|boreal|borer/M|boride|borneol|borough/M|borrowing/M|bort|boschvark|bosket|bosomy
bossily|bot/S|botanize/DSG|botcher/M|botfly/S|bothered/U|botryoidal|bottleneck/MS|bottomless|botulinum|bouffant/SM|boughpot|boule/S|bounce/DRSMZG|bouncy/RTP|bounden
bounteous/YP|bounty/SM|bourgeois/M|bourne/S|bout/MS|bovid/S|bowdlerism|bowel/SM|bowfin/S|bowleg/SM|bowline/SM|bowmen|bowstring/SM|boxberry/S|boxfish|boxlike
boxy/RT|boyfriend/MS|boyla|bpm|brabble/GDS|bracer/MS|brachial|bracing/Y|brackish/P|bracteole/S|bradytelic|braggart/SM|brail/GDS|brainpower/S|brainwork|brakeless
braless|branch/JGMDS|branded/U|brandling|branny|brashy|brass/MS|brassica|brassiness/M|brattice/DSG|braunite|braveness/M|bravura/SM|brawn/M|bray/DRGSM|brazer/M
brazilin|breadboard/SM|breadline/MS|breadstuff/S|breakaway/MS|breakfront/MS|bream/MS|breastfeed/GS|breathing/M|bred/I|breeks|breezily|bregmata|brethren|brevetting|brew/MDRZGJS
brewhouse|briarroot/S|bribery/M|brickkiln/S|brickwork/M|bricole/S|bridesmaid/MS|bridle/DSMG|brie/MZR|briefer|briefness/M|briery|brigand/SM|brigantine/MS|brightness/MS|brilliance/M
brim/MS|brimmer|brine/M|brink/SM|brioche/SM|bris/C|briskness/M|britska|bro/SMH|broadband/M|broadleaf|broadness/M|broadtail/S|broch|brocket/S|broil/SMDRZG
brolly/S|bromeosin|brominate/GDS|bronc/SM|bronchus/M|brood/SMDRZG|broodmare/MS|brooklet/SM|broomcorn/S|broth/MRZ|brouhaha/SM|brown/SMDRJPTG|brownness/M|browser/M|brucine/S|bruised/U
brumal|brunet/SM|brushed/U|brushwork/M|brusquerie|brutalist|brute/RSM|bryology|btl|bubal|bubblegum/M|bubonic|buccinator|buckboard/MS|buckeye/MS|bucko
buckshee|buckthorn/S|bucolic/MS|budded/E|buddle|budgerigar/MS|budgie/SM|buff/AMDGS|buffet/SMDRGJ|buffoonery/M|bugaboo/SM|bugged/C|buggy/RSMT|bugleweed/S|buhrstone|buildup/SM
bulb/MS|bulbous|bulginess/S|bulkhead/MS|bull/MDGS|bullbat/S|bulldoze/ZGDRS|bullfinch/MS|bullring/MS|bullyboy/S|bulrush/MS|bumbailiff|bumbler/M|bummalo|bumming|bumpiness/M
bumpy/PRT|bunco/SMDG|bung/MDGS|bungle/DRSMZG|bunk/CDRGS|bunkum/M|buntline|buoyancy/M|buran|bureau/SM|burette/S|burgeon/DSG|burghal|burgle/DSG|burgrave/S|burier
burl/MDS|burley|burnable/SM|burnish/ZGMDRS|burnsides|burrito/MS|burrstone|bursar/SM|burstone|bury/ADSG|bused|bushcraft|bushhammer|bushing/M|bushmen|bushwhack/DRSZG
business/MS|busk/DRZGS|busmen|bustee|busy/DRSTGP|but/ACS|butanol/S|butler/SM|butted/A|butternut/SM|butting/A|buttonball|buttress/MDSG|butylene/S|butyrin/S|buyback/SM
buzzard/MS|buzzword/SM|by/M|byline/RSM|byplay/M|byroad/SM|bystreet|byword/SM|cabalism|cabana/SM|cabbed|cabernet|cable/MGDS|cabob|cabotage/S|cabriolet/SM
cachalot/S|cachexia/S|cacique/S|cacodyl/S|cacography/S|cacophony/SM|cad/SM|cadaverine/S|caddish/YP|cadelle|cadenza/SM|cadger/M|cadre/MS|caducous|cafeteria/MS|caffeine/M
cageling|cagily|cahoot/MS|cairn/MS|cajeput|cajolery/M|cakewalk/SM|calaboose/SM|calamari/SM|calamitous/PY|calash/S|calcaneus|calceiform|calcicole|calcium/M|calculous
calender/MDGS|calendula/S|caliber/SM|calibrator/SM|calicoes|calipash|caliphate/MS|callable|called/U|calliopsis/S|callow/RYPT|calmative|calpac|calumniate/GNDS|calumny/SM|calvary/S
calycine|camail/S|camber/MDSG|cambogia|camcorder/SM|cameleer|cameo/MS|cameramen|camisado|camouflage/MZGDRS|campaign/SMDRZG|campfire/SM|camphorate/DSG|campo|campus/MS|can/SMDRJZG
canal/MS|canalize/GDS|canasta/M|cancel/DRBSZG|cancroid/S|candent|candida|candidness/M|candlepin|candy/GDSM|cane/SM|canescent|canikin|cankerous|cannabis/MS|cannery/SM
canniness/M|cannonade/MGDS|cannonry|cannular|canoeist/SM|canoness|canonicity|canonry|canso|cantabile|cantata/MS|cantered|canthus|cantillate/GDS|canto/MS|cantor/MS
cants/AEC|canvas/MGDS|canyon/MGS|caoutchouc/S|capable/I|capacitor/SM|capelin/S|capful/S|capillary/SM|capitalist/SM|capitalize/ADSG|capitol/SM|capitulate/ADSXGN|capitulum|capon/MS|cappuccino/SM
caprice/SM|caprifig/S|capsaicin/S|capsize/DSG|capsulate/DN|captain/SMDG|captious/YP|captivator/SM|capture/ADSMG|capybara/S|carabineer/S|caracole/GDS|carat/MS|caravel/SM|carbine/SM|carbolic
carbonades|carbonic|carbonous|carcinogen/SM|carcinoma/MS|cardamom/SM|cardholder/S|cardigan/SM|cardsharp/MRZGS|careen/DRGS|carefree|caretaker/MS|cargoes|caricature/MGDS|carioca|carjack/JSDRZG
carl/G|carmaker/S|carnage/M|carnassial|carnet|carnivore/SM|carny/SM|caroler/M|carotenoid/S|carousel/SM|carpark|carper/M|carpeting/M|carport/SM|carrageen/S|carrel/MS
carriole|carroty|carryon|carsick/P|carte/S|cartelize|cartomancy|cartoonist/MS|cartulary|carve/JZGDRS|carvery/S|casaba/MS|cascarilla/S|casebook/S|caseharden/DGS|casemaker
caseous|caseworm/S|cashbox/S|cashier/GSMD|casino/MS|cassareep/S|cassette/MS|cast/ASGM|castellan|caster/M|castor/MS|castrator|casuist/SM|cat/SM|catabolite|catafalque/MS
cataleptic/MS|cataloged/U|catalysis/M|catalyze/GDRS|catamnesis|cataphyll|catapult/GMDS|catarrhine|catch/ZGJLMRS|catchment/MS|catechetic/S|catechu/S|catenane|cater/ZGJDRS|catgut/M|cathead
catheter/SM|cathodal|catholic/Y|catholicon|catkin/MS|catnap/MS|catoptrics|cattalo/S|cattily|cattle/M|catty/TPR|caudad|caudillo|cauldron/MS|cauline|caus
causation/M|causeless|causeway/SM|causticity/M|cautery/S|cavalry/SM|cave/DRSMZG|caveman/M|cavernous/Y|cavicorn|caving/M|cavy/S|cayuse/MS|ceasefire/MS|cecal/Y|cede/AFDSG
ceiba|ceiling/M|celeb/S|celesta/MS|celibacy/M|cella|cellblock/S|cellobiose|cellular/SM|cellulitis/S|cellulous|celtuce|cement/MDRZGS|cementum/M|cense/IGDS|censorial
censure/BDRSMZG|centaur/SM|centenary/SM|centesimal/Y|centigram/SM|centimeter/MS|centistere|central/SMY|centric/F|centriole/S|centrosome/S|cents|centurial|cephalad|ceraceous|ceramics/M
ceratodus/S|cere/DSLG|cerebra|cerebritis|cerebrum/MS|ceremonial/SMY|ceria|cermet/M|certain/UY|certify/DRSNXG|cerulean/M|cerussite/S|cervicitis/S|cesarean/MS|cessation/MS|cesspool/MS
cestus|cetane|cg|chacma/S|chador|chaffinch/MS|chain/UGDS|chair/GMDS|chairwomen|chalk/GMDS|chalky/PRT|challenged/U|challot|chalybeate|chamaeleon/S|chamberpot/S
chamfer/GSD|champ/ZGMDS|champerty|chance/MGDS|chancroid/S|chandelle/DSG|changed/U|changeover/SM|chanter/M|chaotic|chaparral/SM|chape|chaplain/MS|chapman|chapping|char/SM
charcoal/MS|chare|charger/SM|charioteer/MS|charity/SM|charlatan/SM|charlock/S|charmeuse|charpoy|charted/U|charterer/MS|chartulary|chase/MZGDRS|chasse/DS|chassis/M|chastise/DRSZGL
chasuble/SM|chatelain|chatoyancy|chattel/MS|chattily|chaudfroid|chausses|chauvinist/SM|chayote|cheapish|cheat/ZGMDRS|checkable/U|checker/MDGS|checkers/M|checkoff/SM|checkroom/MS
checky|cheek/GMDS|cheekpiece/S|cheerer/M|cheese/MGDS|cheesy/TPR|chela/S|cheliform|chemical/SMY|chemisette|chemist/MS|chemurgic|chenopod|chernozem|chersonese|cherubic
chervonets|chessmen|chestily|chetahs|chevet|chevron/MS|chewer/M|chez|chiack|chiasma/S|chibouk|chicanery/SM|chickpea/SM|chico|chief/TMRYS|chifforobe
chigoe/S|childcare/M|chili/M|chiliast|chilies|chilling/Y|chimb|chimere|china/M|chinch/S|chinfest|chinned|chinook/S|chintzily|chipboard/S|chipper/MS
chiral|chiropody/M|chirp/GMDS|chirrup/GMDS|chiseler/M|chiton/S|chivalric|chivaree/S|chlamys|chlorate/S|chlorinate/GNDS|chlorite|chlorosis|chock/GMDS|chocolate/MS|choir/MS
chokeberry|choker/M|choler/M|chook|choosy/TPR|chopine/S|choppily|chopstick/SM|chord/MS|chore/XMNS|choriamb|chorister/SM|chose|choughs|chrisom/S|chromatin/M
chromogen|chromomere|chromous|chronic|chronicled/U|chronopher|chrysolite/S|chthonian|chubbiness/M|chuckle/MGDS|chufa/S|chugalug|chukka/MS|chummed|chummy/PTR|chunkiness/M
church/MSY|churchlike|churchyard/SM|chyack|ciao/S|cicala/S|cicatrize/GDS|ciceroni|cider/S|cigarillo/MS|ciliate/FDS|cimbalom|cinchona/SM|cinchonize|cine|cinematize/GDS
cinerator|cinnabar/M|circa|circlet/MS|circulated/U|circumvent/DSGV|circusy|cirrhoses|cisalpine|cislunar|cist|cisternae|citify/NGDS|citole|citreous|citrine/S
citrus/MS|citywide|civically|civility/ISM|civism|clabber/DGS|claddagh|cladistic/S|claim/CKEAGDS|claimer/CEMS|clambake/MS|clammer|clammy/PTR|clampdown/MS|clangorous/Y|clansman/M
clap/SM|claque/MS|clares|clarinet/SM|clarity/M|clary/S|class/GMDS|classify/ACSDGN|classism|classroom/MS|clathrate|clausal|claver/GDS|clavier/M|claw/CSGD|clayier
claypan|cleaning/M|cleanse/ZGDRS|clearance/SM|clearing/M|clearway/S|cleave/BZGDRS|cleft/MS|clemency/IM|cleome/S|clerestory/SM|clerkship/M|clever/PTRY|cliche/MDS|client/MS|cliff/MS
cliffy/TR|climax/MDSG|climbed/U|cling/SMRZG|clingstone/S|clinician/SM|clinometer/CIS|clipboard/MS|clique/SM|clitorides|cloacae|clobber/SMDG|clockwise|cloddy|clog/US|cloison
clomb|clonidine|clopped|closeout/MS|clothbound|clothing/M|cloture/SM|clouded/U|cloudless|clough|clover/M|clownery|cloying/PY|clubber/S|clubfoot/MD|clubman
clue/MGDS|clumsily|clunk/SMDRZG|clupeoid|clutter/UDSG|clxii|clxvii|cm|cnidoblast|coachload/S|coachwork|coadjutor/MS|coagulable|coalesce/GDS|coalfield/S|coaptation
coarseness/M|coastguard/S|coastline/MS|coated/U|coating/M|coauthor/MDGS|coaxing/Y|cobaltite/S|cobbler/M|coble|cobweb/SM|cocaine/M|coccid|coccyx/M|cochlear|cockalorum
cockatoo/SM|cockcrow/SM|cockfight/MGS|cockiness/M|cockneyism|cockshy/S|cockswain|coco/MS|cocotte/S|codding|codex/M|codicil/SM|codify/XDRSNZG|codswallop|coenosarc|coequality
coercion/M|coeternity|coff/RZ|coffin/SMDG|cogitation/M|cognition/AM|cognizant/IA|cohabitant/MS|coherence/IM|cohesive/YP|cohort/SM|coif/MS|coiffing|coil/UADGS|coital|col/S
colchicine|cole/S|coleoptile|colewort/S|colicky|colitis/M|collagen/S|collarbone/SM|collate/DSXGNV|collation/M|collect/ASGVD|collegia|collegiate|collide/DRSZG|colligate/DSG|collins/S
collocate/MGNDSX|collogue/DSG|colloq|colloquium/MS|collusion/M|cologne/DSM|colonelcy/M|colonic/S|colonize/CAGSD|colony/SM|colorant/SM|coloreds|colorfield|colorway/S|colostomy/SM|colporteur
coltsfoot/S|columbaria|columbine/SM|columella|colza/S|comaker/M|comb/MDRZGJS|combine/ADSG|combo/SM|come/IMZGRS|comedienne/MS|comedy/SM|comestible/SM|comical/PY|comitia|command/SMDRLZG
commanding/Y|commendam|commensal/S|comment/GSMDR|commerce/M|comminate/NX|commission/ACSGD|commissure|committal/SM|committing/A|commode/EIS|commodity/SM|commonweal/MH|commorant|communion/M|community/SM
commutate/DSGNVX|commute/BDRSMZG|comose|compander|compar|comparator/S|compassion/M|compatibly/I|compendium/SM|compete/DSG|competency/IM|complainer/M|complete/PYZTGNBXDRS|completist/S|compliancy/S|complicity/M
compline/S|comply/NDSXG|compony|composedly|composure/EM|compounded/U|compressor/SM|comrade/SMY|con/GSM|concealed/U|conceit/SMD|conception/SM|concerned/UY|concerted/EY|concertize/DSG|concession/RZ
conch/M|conchiolin|concierge/MS|concinnous|conclave/SM|conclusive/IYP|concordant/Y|concrete/DSPMYGNX|concretize/GDS|concussion/SM|condemner/M|condiment/MS|condo/SM|condominia|condyloma|confab/SM
conferring|confidante/SM|configure/ABGDS|confirm/ASDG|confiscate/DSGNX|confiture/S|conflation/M|confluence/MS|conformism/M|confounded/YP|confuse/BRZ|congeal/SBLDG|congeneric|congest/SDGV|conglobate/DSG|congregate/GNDSX
congruent/IY|conic/SM|conidium|coniology|conjoint/Y|conjugate/DSXYGNV|conk/MRZ|connatural/Y|connection/EMS|conniption/MS|conniver/M|conoscenti|conquerer|consenting/U|conserve/BM|considered/U
consistent/IY|consolable/I|consoling/Y|consonant/SMY|conspire/GD|constant/MYS|consuetude/S|consular/K|consult/GSD|consumer/M|consummate/YGNXDS|container/M|contemn/SDRG|contently|contiguity/M|continent/SMY
contingent/SMY|continuo|conto/S|contrabass/S|contract/MDGVB|contradict/BSDRG|contraflow/S|contralto/SM|contrarian/SM|contrast/BMDGVS|contravene/GDRS|contumely/SM|convector/S|convener/MS|convergent|converse/YB
converter/SM|convertite|conveyance/JMZGRS|convince/GDS|convoluted/Y|convulsion/M|cooee|cooked/U|cookie/SM|cookstove/S|coolant/SM|coolness/M|cooncan|coop/MDRZGS|coopery|cootch
copaiba/S|copasetic|copestone|copious/PY|copperhead/SM|coppery|coprolalia/S|copula/SM|copulative/SMY|copyboy|copydesk|copyist/MS|copywriter/MS|coquetry/SM|coquille/S|coralline
corban|corbie|cordial/SMY|cordillera/MS|cordoba/S|corduroys/M|corelation|coreopsis/S|corgi/SM|corium/S|corkboard|corkwood/S|cormorant/SM|cornbread/M|cornea/SM|cornemuse
cornetist/S|cornflakes/M|cornice/MGDS|corniness/M|cornstalk/SM|corolla/MS|coronach|coronary/SM|coronet/MDS|corporal/SMY|corporator/I|corposant/S|corpsmen|corpus/M|corrade/GDS|corrasion/S
correction/SM|correlated/U|correspond/SDG|corrida/S|corrodible|corrosive/PSMY|corrupted/U|corruption/IS|corse|cortege/MS|cortices|cortisone/M|corvee/S|corybantic|coryza/S|coseismal
cosign/ZGSDR|cosmetic/SM|cosmism|cosmology/SM|cosmorama|cossetted|costal|costarring|costless|costotomy|costumier/S|cothurnus|cottager/M|cotton/SGMD|cottonseed/MS|cottony
couch/MDSG|cough/MDJG|coulisse/S|coulter/S|councilman/M|counselor/MS|countable/U|counterman/M|countess/MS|country/SM|countywide|coupling/SM|courlan/S|coursework|courtier/SM|courtship/MS
couteau|couturier/MS|covariance/S|covenant/MDRSG|covenantor|coverall/MS|covert/SPMY|covetous/YP|cow/ZGSMDR|cowbind|cower/DG|cowherb/S|cowl/MDGSJ|cowmen|cowpoke/MS|cowshed/S
coxa|coxcombry|coyote/SM|coze|coziness/M|cpl|crabbed/PY|crabbiness/M|crablike|crackbrain/D|crackhead/MS|cracknel|crackup/SM|craft/SMDG|crafty/RTP|cragsman
crambo|cramoisy|cranage|craniate/S|crankcase/SM|crankpin|cranny/DSM|crapper/S|craps/M|crapulent|crash/MDRSZG|crassitude/S|craunch/GDS|cravenness/M|crawl/SMDRZG|cray/S
craze/DSMG|crazyweed/S|creaky/RPT|creamery/SM|crease/ICGMSD|create/KADSGNV|creative/SMYP|creatural|credendum|creep/SMRZG|creepiness/M|cremate/GNDSX|crenel/SGD|crenulate/DN|creosol|crepitant
crescent/ICF|cress/M|crestless|cretinism/M|crevasse/SM|crewelwork/M|crib/MS|cribbing|crick/SMDG|cricoid|crime/SM|crimple|cringe/DSMG|crinose|cripple/DRSMZG|crises
crispbread/S|crisscross/GMDS|criterion/M|criticizer/M|croakily|crocheter/M|crockery/M|crocoite|cromlech|cronk|crookback/S|croon/SMDRZG|cropped/U|croquette/SM|cross/AUGTSD|crossbill/S
crossfire/MS|crossing/M|crossness/M|crosspiece/SM|crossruff/DSG|crosstree|crosswise|crotchety/P|croupier/M|crouton/MS|crowboot|crowfeet|crownwork/S|crucial/Y|crucifer/S|cruciform/SM
cruddy/TR|crudity/SM|cruet/SM|cruiser/M|crumble/MGDS|crumhorn/S|crumpet/MS|crunchy/TRP|crusade/MZGDRS|crush/MDRSZG|crustacean/SM|crustiness/M|cruzado|cry/CGDRS|cryogenics/M|cryometer/S
cryostat/S|crypt/CS|cryptology|cryptozoic|ct/S|ctenophore/S|cub/ZGSMDR|cubbyhole/MS|cubic|cubiform|cubit/SM|cuckold/MDSG|cuckoopint/S|cucurbit/S|cuddlesome|cudweed/S
cuirass/S|cuke/S|culicid|cull/MDRGS|culm/S|culpable/I|cultch|cultism/M|cultivate/BXDSGN|cultrate|cultus|cum/SM|cumbrance|cumming|cumuli|cuneal
cunning/MRYT|cupboard/SM|cupful/SM|cuppa/S|cupric|cuprous|cur/SMY|curagh|curate/DSMGNV|curatorial|curbside|curcuma|curer/KM|curfew/SM|curie/SM|curious/IY
curl/UDGS|curliness/M|curmudgeon/MYS|currency/SM|currents|curriculum/M|currycomb/SGMD|cursive/AEY|curtate|curule|curvetted|cusec|cushy/RPT|cuspid/SM|cuss/EFGSD|custodial
custom/BSZMR|custumal|cutback/MS|cuteness/M|cuticula|cutin|cutler/SM|cutout/SM|cutting/MYS|cutty|cutworm/MS|cwt|cyaneous|cyanite|cyanotype|cybernaut
cyborg/SM|cycle/ADRSMG|cycling/S|cycloid/S|cyclonite|cyclopes|cyclorama/S|cyclostome/S|cygnet/MS|cylindroid|cymatium/S|cyme/S|cymographs|cynic/SM|cyprinoid|cystectomy
cystocarp|cystoliths|cytolysin|cytotoxic|czarevitch|czarist/SM|dB|dabbing|dabster|dacoit/S|dada/S|dado/M|daff|daffy/PTR|dagger/MS|dagoba
dah|dahs|daimio|daintiness/M|dairying/M|dairywoman/M|dak/S|dalesmen|dally/ZGDRS|dam/SM|damages/M|damascene/DSG|dammed|damnably|damnify|damped/U
dampish|damselfish|danceable|dandelion/SM|dandle/GDS|dandyism|danish/MS|danseuse/MS|dapperness/S|daredevil/MS|daresay|dariole|darkie|darkroom/MS|darn/SJZGMDR|dart/SZGMDR
dashboard/SM|dashing/Y|dasyure/S|datary|date/DRSBMZGV|dateless|dative/MS|datura|daubery|dauntless/YP|davenport/MS|dawdler/M|daybook/S|daydreamer/M|daylights/M|daytime/M
dazzler/M|dc|de/L|deaconry|deadbolt/SM|deadhead/SDG|deadlock/GSMD|deadpanned|deafen/GD|dealer/M|dealt|deanship/M|dearth/M|deathbed/SM|deathless/PY|deathwatch/MS
debag|debate/BMZR|debauchee/MS|debonair/PY|debris/M|debus|decade/MS|decaf/MS|decagrams|decal/MS|decaliters|decanal|decapitate/GDS|decare|deceased/M|decelerate/GNXDS
decemvir|decennial/SMY|deception/MS|decern|decidable/U|deciduous/PY|decillion/H|decimate/DSGN|decisive/IPY|deckhand/SM|declarer/M|declension/SM|decline/BDRSMZG|declivous|decolorant|decongest/V
decorated/U|decorative/Y|decoy/GMDRS|decrement/GDS|decresc|decrial|decumbent|decury|dedicate/AGNVXDS|deduce/GDS|deduction/SM|deem/ASGD|deepfake/SM|deepness/M|deerskin/M|defacement/M
defalcator|defamer/M|defeat/MDRZGS|defeatist/MS|defecatory|defended/U|defensive/MYP|deferrer|defiant/Y|deficient/Y|defilement/M|defined/U|definite/IYVP|definitive/YP|deflation/M|deflect/DGVSB
deformity/SM|defray/BL|defroster/MS|defy/GDRS|degauss/GDRS|degree/MS|dehiscence/S|deictic/S|deify/NGDS|deistic|dejecta|dekaliter/MS|delaine|dele|delectate/N|delete/XGNDS
delftware/M|delict|delimitate/DSGN|dell/SM|deltaic|deluded/Y|delusive/YP|demagogic|demagogy/M|demantoid/S|demarche/S|demean/GDS|demesne/MS|demimonde/M|demirep|demit
democrat/MS|demolish/DRSG|demonical/Y|dempster|demure/PY|demurred|den/M|denazify/GDS|dendrology|deniable/U|denier/M|densimeter/S|dental/Y|denticle/S|dentil|dentinal
dentoid|denudation/M|deodorant/SM|deontology|dep/H|departure/SM|dependably|dependent/IMYS|depilate|deplorably|deployable|deposit/AGMDS|deprave/GDS|depressing/Y|depressor/MS|depurate/V
deputy/SM|derailleur/SM|derby/SM|deride/D|derisory|derivative/MYS|dermatitis/M|dermoid|derrick/SM|derry|descant/M|descriptor/S|desecrator|desert/SDRZGM|deserved/UY|desiccate/DSGNV
desiderate/V|designing/U|desirably/U|desist/SDG|desmid/S|desolation/M|despairing/Y|despicably|despondent/Y|despotism/M|destine/DSG|destrier|detached/U|detainment/M|detected/U|detent/S
deterge|determiner/SM|deterring|dethrone/LG|detonation/M|detriment/SM|detritus/M|detumesce|deutoplasm|devastate/GNDS|develop/ASGDL|deviant/SM|devilish/YP|devilry/SM|devisal/S|devoice/DSG
devoted/PY|devour/SDRZG|dewan|dewily|dextran|dextrorse|dharana|dhole/S|dhyana|diabetic/SM|diabolism/S|diaconate|diadromous|diagenesis|diagnosed/U|diagram/SM
diagrammed|diakinesis|dialectic/SM|dialectics/M|dialing/S|dialogist|dialysis/M|diamagnet/S|diameter/SM|diamine/S|dianetics|diapason/SM|diaphane|diaphony|diaphragm/SM|diarrhea/M
diary/SM|diastasis|diastolic|diathermic|diatom/SM|diatonic|diatropism|diazole|dib/S|dicast|dices/I|dichloride/S|dichroism/S|dicier|dicker/DG|diclinous
dicrotic|dictation/M|diction/M|didactic/S|diddler/M|didgeridoo/S|didst|die/DSM|dieselize|dietary/SM|dietitian/MS|different/IY|difficile|diffident/Y|diffusion/M|digamma
digerati/M|digestions|digging/S|digit/SM|digitalism|diglot|dignity/ISM|digress/GVDRS|dihedron|dike/MGDS|dilatant|dilatory/P|dilettante/SM|diligent/Y|diluent|diluvial
dimetric|diminuendi|dimmer/SM|dimorph|dimple/DSMG|din/ZGSMDR|dineric|dinge/S|dingle/SM|dingy/RPT|dinned|dinning|dinothere|diode/SM|dioptase|diorama/SM
dip/SM|diphenyl|diphtheria/M|diphthong/SM|diphyodont|diplodocus/S|diplomat/MS|diplosis|dipolar|dipping|dipteran/S|diptychs|directed/U|directness/IM|dirge/SM|dirk/MS
dirtily|disable/DSGL|disbarment/M|disbursal/M|discalced|disclosed/U|discoid|discomfit/DG|discord/SMDG|discoverer/MS|discreeter|discrete/PYN|discursion|discussant/SM|disdainful/Y|disendow
disepalous|disgusted/Y|dishabille/M|dishpan/SM|dishwasher/MS|disjoint/DGS|diskette/MS|dismast|dismember/LGD|dispart|dispelled|dispensary/SM|dispense/BZGDRS|dispersal/M|dispersion/M|dispirited/PY
disposal/SM|disprize|disproval|disquiet/GSMD|disrelish|disrupt/GVSDR|dissent/SMDRZG|dissert|disserve|dissonancy|dist|distant/PY|distich|distingue|distortion/MS|distrait
disturber/M|disulphide|disyllable/S|ditheism|dithionite|ditsy|ditty/SM|diurnal/Y|divalence|dive/MZTGDRS|divergency/S|divest/SLDG|divided/U|divinatory|divinity/SM|division/MS
divulgence/S|dixie/S|dizzily|djellaba/MS|dlvy|dob/S|dobby|dobro|docile/Y|docket/SMDG|dockworker/MS|doctorate/MS|doctrine/MS|documented/U|dodecagon/S|dodgy/RT
does/AU|dog/SM|dogcatcher/SM|dogfight/SM|dogger|doggish|doghouse/SM|doglegging|dognapper|dogtooth|dogvane|doing/USM|dolce|doleful/YP|dollarfish|dolly/SM
dolomitic|dolorous/PY|domainial|domination/M|domineer/SGD|dominion/SM|donee/S|donjon/S|donnee|donuts|doodle/DRSMZG|doohickey/SM|doomsayer/MS|door/IS|doorjamb/S|doorman/M
doorplate/SM|doorway/SM|dopamine/S|dopey|dopiness/M|dora|dorm/MRZS|dormeuse|dormouse/M|dorsad|dory/SM|dosimeter/SM|dosshouse/S|dotage/M|dote/S|dotter
dotty/RPT|doubleton/S|doubly|douceur|doughnut/SM|douma|dourness/M|dovecot/S|dovetail/MDSG|dowager/MS|dowel/SMDG|dowitcher/S|downcast|downfall/SMN|download/MDBSG|downpour/MS
downscale|downsizing/M|downstate/M|downtempo|downtown/M|downward/YS|dowry/SM|doyenne/MS|dozily|dr|drabbet|drachma/MS|draftily|drafty/RTP|dragging|draghound
dragon/SM|dragonnade|dragster/S|drainer/M|drama/SM|dramatist/SM|drank|drapery/SM|dratted|drawbar|drawing/M|drawn/AI|drawtube|dread/SMDG|dreamer/M|dreamless
drear|dredge/DRSMZG|dreggy|drench/GDS|dressiness/M|dressy/TPR|driblet/MS|drifter/M|drill/SMDRJZG|drink/SMRBJZG|drip/MS|drippy/TR|drivel/SZGMDR|driver/M|drizzle/MGDS|droit
drolly|drongo|droopiness/M|dropkick/MS|dropout/SM|droppings/M|dropwort|drossy|drover/M|drowsily|drubbed|drudgery/M|druggie/SM|drugstore/MS|druidism/M|drumfish
drummer/SM|drunkard/MS|drupe/SM|dry/ZTGDRSMY|dryish|drysalter|dual/YS|dubbed|dubiety/M|dubitable/I|ducat/SM|duck/JMDGS|duckpin/S|duckweed/M|ductile/I|ducts/FIKC
dudgeon/M|dueler/M|duenna/MS|duffer/M|duh|dulcet|dulcinea|dulled/U|dulosis|dumb/RYPT|dumbness/M|dumdum/MS|dumpcart/S|dumpling/SM|dun/SM|dung/MDGS
dunite|dunned|dunnite|duo/SM|duodena|duodenum/M|duopoly/S|dupe/MZGNBDRS|duplet|duplicate/AGNDS|duppy|duramen/S|durative/S|during|durst|dusky/RTP
dustcloth|dustily|dustmen|dustup/S|dutiable|duumvir|dux/A|dweller/M|dwt|dybbuk/SM|dyeing/S|dyewood/S|dynamic/MS|dynamism/M|dynamo/SM|dynamotor
dynasty/SM|dysarthria|dyslalia|dyslogia|dysphagia|dysphemism|dysplasia/S|dystopia/S|dysuria|ea|eagle/MS|eagre/S|earbud/SM|earful/SM|earless|earmark/SMDG
earner/M|earphone/MS|earring/SM|earth/UDYG|earthlight|earthmen|earthquake/SM|earthshine|earthworm/MS|earwitness|easement/SM|east/MG|easterner/M|easygoing|eaten/U|eave/MS
ebonize/DSG|ebulliency|ecbolic|ecchymosis|ecdysiasm|ecesis|echinate|echo/MDRGS|echoism|echopraxia|eclogite|ecocide/M|ecologist/MS|economical/UY|ecospecies|ecotourism/M
ecphonesis|ectoenzyme|ectophyte|ecu/S|ecumenist|edacious|eddo|edema/SM|edgebone|edgily|edh|edict/SM|edify/DRSZGN|editable|editorial/SMY|editorship/SM
educable/UI|education/AM|educations|educible|eellike|eerily|efface/DRSLG|effective/IPY|effectual/IYP|effeminacy/M|efferent|effete/YP|efficacy/IM|effleurage/S|effluence/M|effluvium/M
effortless/YP|effulgent/Y|egg/ZGSMDR|eggnog/M|ego/SM|egoistical/Y|egress/MS|eide/ZR|eightball|eightieth/M|eikon|eisegeses|ejaculate/GNXDS|eject/SDGVL|eke/DSG|elapid/S
elastance/S|elastomer/S|elaterin|elbow/SMDG|elderberry/SM|elecampane/S|electable/U|elective/MS|electret|electro|electrode/SM|electuary|elegant/IY|elegit|element/MS|elemi/S
elevate/XDSGN|elevens/S|elf/M|elflock|elide/DSG|eliminate/XDSGNV|elision/MS|elixir/SM|ellipse/MS|elliptic|elocution/M|eloign|elopement/MS|elsewhere|eluviation|elvish
emaciate/GNDS|emanate/XDSGNV|emarginate|embank/SLGD|embargoes|embarkment/S|embed/SL|emblaze|emblem/SM|emblements|embolden/DGS|embolism/MS|embonpoint/S|embossment/S|embower/GD|embracery
embrocate/NX|embrue|embryol|embryology/M|embryotomy|emend/SBDRG|emerge/ADSG|emerita|emery/M|emf/S|emigre/SM|emirate/MS|emissivity/S|emitting|emmetropia|emollient/MS
emotion/M|empale/DSG|empathic|empennage/S|emphasis/M|emphysema/M|empirical/Y|employment/UAM|empoverish|emptor|empyreal|emulation/M|emulsifier/M|emulsoid|enabler/MS|enallage
enamor/SGD|encage|encaustic/S|enchanted/Y|encipher/SLGD|enclasp|enclose/GDS|encoder/M|encomium/MS|encounter/GSMD|encrimson/GSD|encrust/DGS|ency|encystment/M|endanger/SGDL|endbrain
endeavor/GSMD|endemism/S|endive/SM|endmost|endodermis|endoergic|endogen|endomorph|endomorphy/S|endoplasm/S|endorsed/U|endorsor|endosteum|endow/SDRLG|endpoint/SM|endurable/U
endways|energumen|enervator|enfeoff|enforce/LZGDRS|eng|engager|engine/DSM|enginery/S|englut/S|engorge/LGDS|engrail|engrave/ZGJDRS|enigmatic|enjoin/SLGDR|enjoyable/U
enl|enlistment/AM|enmesh/DSGL|enneagon|enology/S|enosis|enphytotic|enrich/DSLG|enroll/DLSG|enroot|enscroll|enshrine/GLDS|ensign/MS|ensphere|ensurer/M|entail/DSGL
entellus/S|enthetic|enticement/MS|entitative|entoblast/S|entombment/M|entourage/SM|entrance/LDSMG|entrant/SM|entrapper|entreaty/SM|entrench/DSGL|entresol|entrust/SGD|entwine/DSG|enunciator
envelope/SM|envision/DGS|envying/Y|enwrapped|enzymatic|eolian|eoliths|eonism|epact|epaulet/SM|epenthesis|ephahs|ephemera/M|ephemerid/S|ephor|epical/Y
epicarp/S|epicentral|epicrisis|epicurism|epidemic/SM|epidermoid|epidural/S|epigene|epigeous|epigram/SM|epigraphs|epilepsy/M|epilogue/MS|epineurium|epiphyses|epiphytic
episcopal|episcopate/M|epistaxes|epistle/SM|epitaph/M|epitaxy|epithelial|epithetic|epitomize/GDS|epizootic|epode|epos/S|eq|equal/SMDYG|equalize/ZGDRS|equate/DSGNBX
equerry/SM|equinox/MS|equipoise/M|equisetum|equitant|equiv|equivocal/UPY|er/C|eradicant|erasable/I|erbium/M|erection/SM|eremite/MS|erepsin|ergative|ergodic
ergosterol/M|erigeron|eristic|erminois|erogenic|erosional/Y|erotically|erotomania|errant/Y|erroneous/PY|ersatz/MS|ert|eructate/XN|erugo|eryngo/S|erythema
escalade/S|escalator/MS|escape/LMGDRS|escapist/MS|escarole/MS|eschar/S|escolar/S|escritoire/MS|esculent|esker|esophagus/M|espadrille/MS|especial/Y|esplanade/MS|esprit/M|essayer/M
essence/SM|essive/I|estafette|esteem/ESMDG|esthesia|estimably/I|estipulate|estoppel/S|estragon/S|estreat|estrogenic|estrus/MS|esurient|etalon|etcher/M|etesian
ether/M|etherify/DSG|ethicist|ethnarch|ethnogeny|ethologist/MS|ethylate|etiologic|etiquette/M|etymon/S|eucalyptus/MS|euchology|euclidean|eudemonism/S|eugenicist/MS|euglena/S
eukaryotic|eulogistic|eulogy/SM|eunuchs|eupepsia|euphonium/S|euphuist|eureka|euro/MS|eurythmic/S|eustatic|euthanize/DSG|eutrophic|evacuate/XDSGN|evader/M|evaluation/AM
evanescent/Y|evaporable|evasive/YP|even/MDRYTGSJP|evenness/UM|eventuate/GNDS|evert|everyday|everything/M|evictee|evident/Y|evildoer/SM|evilness/M|evocative/YP|evolution/M|evzone
exabyte/MS|exacting/Y|exactor|exaltation/M|examinee/S|exanimate|exarchate|excavation/M|excel/S|excellent/Y|exception/BSM|excessive/PY|excise/BXDSMGN|excitation/SM|exciter/M|excl
exclave|excogitate/DSG|excreta/M|excruciate/XGNDS|excursive/YP|excusatory|exec/MS|execration/M|execute/BXGNVDRS|executor/MS|exegesis/M|exempla|exemplary/P|exemplum|exenterate|exercise/DRSBMZG
exergue|exfoliant|exhalation/MS|exhilarant|exigency/SM|exiguous/PY|exine|exit/MDGS|exocentric|exodus/MS|exogamy/S|exorable/I|exorcism/SM|exospore|exothermic|exotically
expand/BGSDR|expansible|expat/S|expediency/IM|expediter/M|expelled|expend/ZGSBDR|expense/MS|expert/SPMY|expertness/M|expiator|expire/DSG|explicable/I|explicator|explode/ZGDRSB|explosion/SM
exponent/MS|export/BSZGMDR|expose/DRSMG|expositor/SM|expounder/M|expulsive|expurgated/U|exquisite/YP|exsanguine|exsiccate|extend/SZGDRB|extinguish/ZGBDRS|extoller/S|extra/SM|extract/BMDGVS|extreme/PMYTRS
extremity/SM|extrinsic|extrovert/SMD|extrusive|exudate/NVS|exultant/Y|exurban|exuviate/GDS|eyebolt|eyedropper/SM|eyeing|eyeleteer|eyeopening|eyeshot/S|eyestalk|eyewash/M
eyre|fa/MH|fabliau|fabricate/DSGNX|fabulous/PY|face/CAGDS|faceless|facetiae|facies|facsimile/DSM|factional|factitive|factorage|factory/SM|facture|fad/GJSMDR
fade/MS|fado|fag/SM|faggot/SM|fail/DGJS|fain/RT|faintness/M|fairish|fairy/SM|faithless/PY|fajita/SM|fakery/S|falcate|falconer/M|faldstool|fallacy/SM
falloff/SM|falsehood/SM|falsie/SM|falsifier/M|falter/GSJMDR|fame/D|famine/SM|fan/SM|fanaticize|fanciful/YP|fancy/DRSMZTGP|fane/NX|fang/MDS|fanned|fantail/MDS|fantasm
fanzine/MS|farad/SM|faradmeter|farceur|fare/MGDRS|farinose|farmhand/SM|farmstead/MS|farouche|farrier/MS|farsighted/P|fasces|fascicule/S|fascist/MS|fast/MDRTGSJP|fastener/SM
fastigiate|fatal/Y|fateful/YP|father/SGMDY|fathomless|fatigues/M|fatso/S|fatter|fatty/RSMTP|fauces|faultless/PY|fauna/SM|fauve|fave/S|favorable/P|favorite/SM
fawner/M|fayalite|fealty/M|fearing/U|fearsome/PY|feasibly|feather/SJGMD|feathery/TR|featurette/S|febrifugal|fec|feck|feculae|fecundate/GNDS|fedayeen|federalist/MS
federated/U|fee/RSM|feebleness/M|feedbag/SM|feedstock|feelgood|feign/SDRG|feisty/PTR|felicity/ISM|fell/MDRZTGSB|fellahin|fellator|fellowman/M|felon/SM|felsite|female/PSM
femineity|feminism/M|femme|fen/SM|fencible|fenestella/S|fenland|fenny|feoffee|feria/S|fermata|fermi/S|fernery|ferocity/M|ferriage|ferrite/S
ferrule/MS|ferrymen|fertilize/BDRSZG|ferule/SM|fervidness/S|festinate/N|festivity/SM|fetal|fetching/Y|fetid/PY|fetishism/M|fetor/S|fetterlock|feu|feudalism/M|feuilleton
few/TPMR|fezzes|fiancee/MS|fiat/MS|fibbing|fiberglass/M|fibrillate/GNDS|fibrinogen/S|fibrinous|fibroma|fibrous|fibulae|fickle/RPT|fictile|ficus/M|fiddler/M
fidge|fiducial|fiefdom/MS|fieldfare/S|fieldsmen|fiend/SM|fierily|fife/MZRS|fifteenths|fiftieths|fightback|figural|figurative/YP|figurer/S|filagree/S|filar
filarian|filbert/MS|fileable|filet|filibuster/MDRSZG|filigree/DSM|filler/MS|fillister|filmily|filoplume|filthily|filtrate/IGNDS|fimbria|finagler/M|finalist/SM|financing/M
finder/M|fine/CAFTGDRS|finery/AM|finfoot|fingermark/S|fingertip/MS|finicking|finish/ADRSZG|finiteness/IS|finny|fioritura|firearm/SM|firebird/S|firebox/MS|firebrick/SM|fired/U
firefight/MRSZG|fireguard/S|firelock/S|fireplug/MS|firescreen/S|firetrap/MS|firewater/M|fireworm|firry|firstling|fiscal/MYS|fishcake/SM|fishery/SM|fishily|fishmonger/MS|fishtail/DGS
fishy/TRP|fistfight/MS|fisticuffs/M|fitch/S|fitment/S|fittest|fivefold|fixable|fixed/YP|fixity/M|fizzle/DSMG|fl/D|flabbiness/M|flaccid/PY|flacon|flagellar
flagged|flagitious/PY|flagpole/SM|flagship/SM|flair/SM|flakily|flamage|flambeed|flamboyant/Y|flameproof/DGS|flammable/SM|flank/SZGMDR|flap/MS|flapper/SM|flash/ZTGMDRS|flashcard/SM
flashily|flashover|flat/MYPS|flatcar/SM|flathead/S|flatling|flatten/SDRG|flattery/M|flattish|flatulent/Y|flatwise|flaunting/Y|flavine|flavor/MDSGJ|flavorless|flaw/MDGS
flax/MN|flea/MS|fleam|flection/IACS|fledgy|fleecily|fleeringly|fleetness/M|fleshless|fletch/R|flex/AMS|flexile|flextime/M|fley|flickering/Y|flight/MDS
flightpath|flimsiness/M|fling/SGMR|flinty/TRP|flipped|flippy/S|flite|flitting|floater/M|floc/S|flocculate/DSGN|flocculus|flocky|flogger/SM|floodgate/MS|floodwater/MS
flooring/M|floozy/SM|flopper|floppy/PRSMT|floreated|floriated|floridity|florin/SM|flory|flotage|flounce/DSMG|flourish/GMDRS|flow/IMGS|flowerer|flowering/S|flowery/PTR
flu/M|fluctuant|fluency/M|fluffily|fluid/SMYP|fluidize/D|flume/SM|flung|fluor/S|fluorite/M|fluoxetine|flute/DRSMG|fluviatile|fluxion/S|flyback|flyby/M
flyleaf/M|flypaper/SM|flyswatter/MS|flyweight/SM|foal/MDGS|foamy/RTP|focaccia|focus/ADSG|foehn/S|fog/CS|fogeydom|foggily|foghorn/MS|foil/MDGS|foison|foldboat
folia|foliate/CGNDS|folio/SM|folium/S|folkloric|folksiness/M|folksy/PTR|follicle/MS|follower/M|foment/SZGDR|fondle/DSG|fontanel/MS|foodie/SM|foolery/SM|foolish/YP|foot/MDRZGSJ
footboard/S|footfall/MS|footie|footlight/S|footloose|footnote/MGDS|footpaths|footrest/MS|footstall/S|footwall/S|footworn|foppery/M|fora|forbear/SMRG|forbidden|forborne
forceful/PY|forceps/M|fordable/U|forearm/GSMD|forebrain/S|foreclose/DSG|forecourt/SM|foredoom/DGS|forefoot/M|foregoes|forehand/MDS|foreignism|foreknow/GS|foreland|foreman/M|forename/MDS
forensics/M|forepaw/S|forerunner/MS|foresee/RSBZ|foreseen/U|foresheet|foreshown|forestland/M|foretold/U|forewoman/M|foreyard|forficate|forge/DRSMZGVJ|forgetful/YP|forging/M|forgoer/M
forgotten/U|forkful/SM|formalin/S|formant|forme|formulated/U|formwork|fornicator/MS|forsook|forswear/SG|fort/MS|forthright/YP|fortieths|fortify/DRSNZGX|fortnight/MYS|forum/SM
forwent|fossa/S|fossil/SM|fossorial|fou|foulard/M|found/FSDGR|founder/GMDS|fount/SM|fourchette|fourpence/S|foursome/SM|fovea/S|foxfire/M|foxhunt/GS|foxtrot/MS
foyer/SM|fracas/MS|fractional/Y|frae|fragment/GMDS|frailness/M|framboise/S|framework/SM|francium/M|frangible/AI|frank/SMDRYTGP|frappe/DSMG|fraternity/FSM|fraudster/S|fraxinella/S|frazzle/MGDS
free/YTDRSP|freeboot/ZR|freedmen|freeform|freeholder/M|freeload/SDRZG|freewill|freezer/MS|freighter/M|french|frenulum|freq|fresco/M|freshener/M|freshness/M|fretful/YP
fretter|friable/P|fribble|fricative/SM|fridge/SM|friendless/P|frig/S|fright/SXGMDN|frigidness/M|frilly/PTR|frippery/SM|friskily|frit|fritter/MDSG|frivolous/PY|frizz/MDSYG
frogfish|frogman/M|frogmouths|frolicked|from|frons|frontal/Y|frosh/M|frostbite/MGS|frosting/SM|frothily|frottage/S|frow|frowning/Y|frowzy/TPR|fructuous
frugalness/S|fruitarian|fruitful/UP|fruitiness/M|fruity/TPR|frumpily|frutescent|ftp/ZGS|fuck/SMGDRZ!|fucus/S|fugacious/PY|fugato|fugue/SM|fulfill/LDRGS|fulgent/A|fulgurite
fullback/MS|fullness/M|fulminant|fulvous|fumble/DRSMZG|fumigant/MS|fuming/Y|functor|fundraiser/MS|funerary|fungi|fungicide/MS|fungoid|funicle/S|funiculus|funky/PRT
funnest|funnyman/M|furbelow/SMD|furculum|furfuran/S|furlana|furmenty|furnished/U|furor/SM|furriery|furry/ZTRP|furuncle/S|furzy|fuse/CAIFGDS|fusibility/M|fusilier/SM
fusionism/I|fussiness/M|fustian/M|fustiness/M|futile/Y|futtock|futuristic|futurology/M|fuzzily|fwy|g/SNRXTVB|gabber|gabbro/S|gable/DSM|gadabout/SM|gadfly/SM
gadid|gadroon|gaffer/M|gagger|gagmen|gaily|gainless|gainsayer/M|gala/MS|galantine/S|galena/M|galimatias|gall/MDGS|galleass|galley/SM|gallinule/S
gallivant/GSD|gallon/SM|gallop/SMDRG|gallstone/MS|galore|galvanic|galvanize/DRSG|gamb|gambeson|gambler/M|gambrel/S|gamelan|gamesome|gamete/SM|gamine/SM|gammadion
gan|gangboard/S|gangling|gangplow|gangsta/S|gangue|gannet/SM|gantline|gapeworm|garage/DSMG|garbanzo/SM|garden/SZGMDR|garderobe|garget/S|garish/PY|garlicky
garnierite/S|garrison/MDSG|garrulous/PY|gaselier|gasiform|gaslight/MS|gasohol/M|gasometry|gasses|gastight|gastrin|gastrula/S|gate/MGDRS|gatepost/MS|gatherer/MS|gator/SM
gaucho/SM|gaudiness/M|gaugeable|gauntness/M|gaussmeter|gauzy/RPT|gavelkind|gawk/DRGS|gawp/DGS|gaze/MZGDRS|gazer/M|gazpacho/M|gearing/M|gecko/SM|geek/MS|gelatin/M
gelatinous|gelding/M|gelled|gemma|gemologist/MS|gemstone/MS|geneal|genealogy/SM|generalize/BGDS|generation/ASM|generatrix|generous/UY|genet/S|geneticist/MS|geniality/FM|genii
genit|genitals/M|genoa|genomic/S|genre/SM|genteelism|gentilism|gentleness/M|genuflect/DGS|genuine/PY|geocentric|geochemist|geodesic/SM|geographer/SM|geoid|geologist/MS
geomancy|geometry/SM|geophilous|geophyte/S|georama|geostatic/S|geothermal/Y|gerbil/MS|geriatric/S|german|germanic|germicide/MS|germinate/GNVDS|germy/TR|gestaltist|gesundheit
getter|gewgaw/SM|gharry/S|ghazi|giantess/MS|gib|gibbon/MS|gibbsite|gid|gie|gigabit/SM|gigahertz/M|gigantic|gigapixel/MS|giggle/DRSMZG|gigot/S
gilder/M|gillie/S|gilthead|gimcrack/SM|gimmal|gimmicky|ginger/GSMDY|gingery|gingivae|ginkgo/M|ginny|giraffe/MS|girder/M|girlhood/SM|giro/S|girths
gite/S|giveback/MS|gizzard/MS|glaceing|glaciation/M|glaciology|gladder|gladiator/SM|gladiolus/M|glaikit|glam|glamour/GMDS|glandes|glans/M|glasnost/M|glassful/SM
glassiness/M|glasswork/ZRS|glaucoma/M|glazed/U|gleam/SMDGJ|gleanings/M|gleeful/YP|gleet/S|glenoid|glib/YP|glide/DRSMZG|glimmer/MDGJS|glioma/S|glisten/MDSG|glitter/MDSG|glitz/M
gloaming/M|global/Y|globalize/GDS|globose|glochidium|glomerule|glomerulus|gloomily|gloppy|glorious/IYP|glossal|glossiness/M|glossy/PTRSM|glottis/MS|glow/MDRZGS|glowworm/MS
glucagon/S|glucose/M|gluey|glum/YP|glumness/M|glutamine/S|glutelin/S|glutting|gluttony/M|glycine/S|glycol/S|glyph|glyptic/S|gm|gnat/MS|gnathonic
gnome/SM|gnomon/S|gnostic/KS|go/JMRHZG|goalie/SM|goalmouth|goaltender/MS|goatherd/MS|goatsucker/S|gobbet/SM|gobbler/M|gobo|god/SM|goddammit|godfather/SM|godless/PY
godly/URTP|godroon|godspeed|goethite/S|goggles/M|goiter/SM|goldbrick/ZGSMDR|goldeneye/S|goldfield/S|goldmine/SM|goldthread/S|goliard|gomphosis|gonadic|gondolier/SM|gonif
gonna|gonocyte|gonzo|goodbye/MS|goodly/TPR|goods/M|gooey|goofiness/M|googol|gook/MS|goose/DSMG|goosefoot/S|goosestep/S|gopak|gorblimey|gorge/AEGSD
gorget/S|gorily|gormandize/DRSZG|gorse/M|gosling/SM|gossamer/M|got|gotta|gouger/M|gourde/MS|gout/M|govern/DGSBL|governess/MS|gown/MDGS|goyish|grabber/MS
grace/EDSMG|gradatim|grade/CRBGSD|gradient/MS|gradualist|graduation/M|graffitist|graham/S|graininess/M|gramarye|gran/S|grandam/MS|granddad/SM|grandeur/M|grandiose/YP|grandmamma
grandness/M|granduncle/SM|grant/SMDRZG|granular|granule/MS|granulose|grapeshot/M|graphemics|graphitic|graphology/M|grappa/S|grasping/Y|grassplot|grate/DRSMZGJ|graticule/S|gratin/S
gratuitous/YP|gratulate/N|graveness/M|gravid|gravy/SM|grayish|grazer/M|greaseless|greasily|greatcoat/SM|grebe/SM|greediness/M|greenback/MS|greenfield|greenhorn/SM|greenling
greenroom/SM|greenstone|greet/ZGJSDR|gregarine/S|greisen/S|grenadier/MS|grepping|greybeard/SM|greynesses|gridded|gridiron/SM|grieve/ZGDRS|griffe|grig|grille/MS|grim/DYPG
grime/SM|grimness/M|grindelia|grindstone/MS|grinning|grippe/MZGDR|gripsack/S|grisette|grison/S|grit/MS|gritter/SM|gritty/RTP|grizzly/TRSM|grocer/MS|groggery|grogram/S
grokked|groom/SZGMDR|groomsmen|groper/M|grosgrain/M|grosz|grotty/TR|grouchy/RTP|grounding/M|groundnut/MS|grouper/M|groupware/M|grouty|groveling/Y|grower/M|grown/AI
grub/MS|grubbiness/M|grudge/MGDRS|grueling/Y|gruffness/M|grumbler/M|grumous|grumpy/PRT|grunt/SGMDR|guacharo/S|guaiacol|guanaco/S|guano/M|guardant|guardian/SM|guardsman/M
gudgeon/S|guerrilla/SM|guesthouse/S|guggle/GDS|guideboard|guidepost/SM|guilder/M|guileful/Y|guilloche/S|guiltiness/M|guinea/MS|guitarfish|gulch/MS|gulfweed/S|gullible|gulp/MDRSZG
gumbo/SM|gumdrop/SM|gumming|gummous|gumshoeing|gunboat/SM|gunfire/M|gunk/M|gunman/M|gunnel/MS|gunny/M|gunpoint/M|gunsel|gunsmith/M|gunwale/MS|gurge/DSG
gurgling/Y|gush/MDRSZG|gushy/PTR|gustation/S|gustily|gutbucket|gutsiness/S|gutted|guttle/DSG|guv/S|guzzle/DRSZG|gymnasial|gymnast/MS|gymslip/S|gynandrous|gynecium
gyniatrics|gypped|gypster/SM|gyral|gyratory|gyroplane|gyrose|gyrus/S|habanera|habile|habit/ISBD|habitant|habitue/SM|hack/BMDRZGS|hacker/M|hackish
hackneyed/U|had|hae|haeres|hag/SM|haggadist|haggish|hagiocracy|hagride|hail/MDRGS|hairball/MS|hairbrush/MS|haircutter|hairless|hairpiece/MS|hairstreak/S
hajes|hake/MS|halala|hale/IZTGDRS|halfbeak/S|halftime/MS|halfwit/SM|halidom|hallah|hallmark/GMDS|hallux|halocarbon/S|haloid|halt/MDRZGS|halutz|ham/SM
hamburger/M|hammer/MDRSJZG|hammerlock/SM|hammy/TR|hamstring/GSM|hanaper|handbag/SM|handbook/MS|handcart/MS|handcuff/MDGS|handgrip/S|handicap/MS|handicraft/MRS|handiwork/M|handled/U|handmaid/XMNS
handover/S|handsel|handwork/M|handy/UTR|hangar/MS|hanging/M|hangout/SM|hanker/GJDRS|hanuman/S|happen/SDGJ|happiness/UM|harangue/MGDRS|harassment/M|hardboard/M|harden/JZGDR|hardhat/MS
hardliner/MS|hardship/SM|hardware/M|hardy/PTR|harelip/SM|hark/DGS|harlot/SM|harmed/U|harmonicon|harmonist|harmonizer/M|harness/UDSG|harpoon/ZGSMDR|harpy/SM|harrier/M|harry/DRSZG
harslet|hartshorn|harvested/U|hash/AMDSG|hassock/SM|hasten/DG|hat/ZGSMDR|hatchback/MS|hatchery/SM|hatchway/SM|hatemonger/MS|hatstand/S|haubergeon|hauler/M|haunt/SMDRZG|haustellum
hautboy/S|haversine|hawfinch/S|hawkish/PY|hawse/RSZ|hawser/M|hayfield/S|haymaking|hayride/MS|haywire|haze/MZGJDRS|hazily|hazy/RTP|headachy|headboard/SM|headcloth
headfirst|headhunter/M|heading/M|headlight/MS|headlong|headmen|headphone/MS|headrest/MS|headstall/SM|headstream|headward/S|headwind/SM|heal/DRHZGBJS|healthcare|hear/AHGJS|hearken/SGD
heart/SMD|heartfelt|hearthside|heartland/MS|heartsease/S|heartworm|heated/U|heathberry|heathenism/M|heathery|heating/M|heaume/S|heavens/M|heaviness/M|heavyset|hebetude/S
heckle/DRSMZG|hectare/SM|hectogram/SM|hectometer/MS|heder|hedonic/S|heel/MDRGS|heeltap|hefty/PRT|hegemony/M|height/XSMN|heir/MS|heirship|helianthus/S|heliometer|heliotype/S
helium/M|hellbent|hellebore/M|hellhound/S|hellkite|helmet/SMD|helot/SM|help/MDRZGSJ|helping/M|helpmate/SM|hematin|hematocele|hematoid|hematology/M|hematosis|hematuria/S
hemialgia|hemline/SM|hemming|hemoglobin/M|hemolysis|hemorrhage/MGDS|henbane/S|henge|henotheism|hep|hepatitis/M|heppest|heptagonal|heptane/S|heptathlon/SM|heralded/U
heraldry/M|herbal/S|herbarium|herder/M|hereat|heredity/M|hereinto|heresy/SM|heretofore|herewith|heritably|herm|hermetical/Y|hermitian|hernial|herniotomy
heroical/Y|heroism/M|herpes/M|herself|hesitant/Y|hesperidin|hetaera|heterodox|heterogamy|heuristic/MS|hewer/M|hexad/S|hexagonal/Y|hexamerous|hexapla|hexastich
hexosan|hey|hgt|hiatal|hibernal|hibiscus/MS|hiccup/GSMD|hid|hide/MZGJDRS|hidroses|hieing|hierarchal|hieroglyph/M|hierogram|higgle/DRSG|highborn
highhanded/PY|highlander/M|highness/M|hight/T|highwaymen|hijacking/M|hila|hill/MS|hillside/SM|hilt/MS|himself|hinder/GDR|hindmost|hindward|hint/MDRZGS|hipbath
hiphuggers|hipper|hipping|hippocras|hircine|hirer/S|hirudin|hiss/MDSGJ|histaminic|histogram/MS|historic|hitch/UDSG|hither|hittable|hivemind/SM|ho/SMDRYZ
hoard/SZGMDRJ|hoarhound|hoarse/YTRP|hoax/MDRSZG|hobble/MZGDRS|hobbyhorse/MS|hobnob/S|hoc|hocus|hodman|hoecake/SM|hog/SM|hogged|hognut|hogwash/M|hoist/SGMDR
hokiest|holdall/S|holding/M|hole/MGDS|holist|holloed|hollowware/S|holmic|holocrine|holohedral|holozoic|holt|homage/MRS|homebody/SM|homegirl/S|homemade
homeopath/M|homeopaths|homer/GMD|homesick/P|homework/MRZG|homicidal|homiletic/S|hominid/SM|homocyclic|homogeny/S|homologize/GDS|homology/S|homonymous|homophobia/M|homozygote|honcho/MS
honester|honeybee/SM|honker/M|honorably/E|honored/U|hood/MDSG|hoodoo/MDSG|hoofbeat|hookah/M|hookup/MS|hooray|hooter/M|hope/MS|hopeless/YP|hopped|hopsack/JGS
hora/MS|horde/DSMG|horizontal/SMY|hormone/SM|hornbill/S|horniness/S|hornstone/S|horny/TRP|horoscope/SM|horrible/P|horridness/S|horrifying/Y|horse/UDSG|horsehide/M|horseless|horsemint/S
horsetail/SM|horsey|horsiness|hortative|hose/MGDS|hosp|hospitably/I|hosta|hostelry/SM|hostility/SM|hotblooded|hotel/SM|hotheaded/YP|hotlink/S|hots/M|hotter
hough|hourglass/MS|houseboat/SM|housecarl|housel|houseline|housemate/S|housetop/SM|houstonia|hoverboard/MS|how/SM|howdy|howler/M|hoyden/MS|hryvnia|hubbub/SM
hubristic|huffily|hug/STMR|hugger|hulk/MSG|hullabaloo/SM|humane/PY|humanist/SM|humanize/CDSG|humanoid/SM|humbler/M|humbugger|humdrum/M|humerus/M|humidifier/CM|humidor/SM
humility/M|humming/S|hummus/M|humoresque/S|humorous/PY|humph/DG|hun|hung|hungriness/M|hunky/RT|huntress/MS|hurdle/DRSMZG|hurl/MDRSZG|hurrah/GMD|hurtful/YP|husband/GMDRS
hush/MDSG|huskily|hussy/SM|hut/SML|huzzahs|hyacinths|hyaloplasm|hybridity|hydantoin|hydracid|hydratable|hydrator|hydrazine/S|hydro/M|hydrologic|hydrolyses
hydrometry/M|hydrophane|hydroplane/GDSM|hydropower|hydrosol|hydrous|hyetograph|hygienic/S|hygrometer/SM|hygroscope/S|hying|hylotheism|hymeneal|hymn/MDSG|hymnody/S|hypallage/S
hyperbaton/S|hyperemia/S|hyperform|hyperon/S|hyperplane/S|hypersonic|hypervisor/MS|hypethral|hyphenate/XDSMGN|hypnoses|hypnotic/SM|hypocorism|hypocrite/MS|hypoderma|hypogeous|hypophysis
hypoxia/S|hypsometer|hyrax/S|hysterical/Y|iPhone/M|iambi|ibid|iceboat/SGMR|iceman/M|ichneumon/S|ichor/S|ichthyol|iciness/M|iconic|iconoclast/SM|iconoscope/S
id/SMY|idealist/SM|ideatum|identical/YP|identity/SM|ideograph/M|ideomotor|idiocy/SM|idiom/SM|idiopathic|idiotic|idle/MZTGDRSP|idol/MS|idolatrous/Y|idyllic|if/SM
ign|ignition/M|ignominy/SM|ignore/GDRSB|ii|ileac|ileum/M|iliac|illation/S|illegality/SM|illegibly|illiterate/PMYS|illogic/S|illuminism|illusion/EMS|illusory/P
image/DSJMG|imaginal|imagist|imam/MS|imbecile/MS|imbiber/M|imbroglio/SM|imide/S|imitable/I|immaturity/M|immensity/SM|immersible|imminence/M|immiscible|immobile|immoderacy
immodesty/M|immoral/Y|immunity/SM|immuration|immutable|impaction/S|impala/SM|impalpable|imparadise|impart/SDG|impassive/YP|impasto/M|impeach/ZGBLDRS|impearl|impeccant|impedance/M
impelled|impend/SDG|imperial/PMYS|imperium|impetigo/M|impiety/SM|impious/PY|implant/BSGMD|implicit/PY|implore/DSG|imply/DSG|impolitic/Y|importune/YGDRS|imposer/MS|imposition/AS|impost/SM
impotence/M|impoundage|impower|imprecator|impregnate/GNDS|impresario/SM|impressive/UY|imprest|imprinter/M|improbable|improper/YP|improve/GBDRSL|impudent/Y|impulsive/PY|impure/RYTP|impute/BDSG
inaction/M|inane/RPYT|inanity/SM|inaugurate/XGNDS|inbeing|inbreathe|incant|incept/V|incessancy/S|incestuous/PY|inchoate/PYNV|incidental/MYS|incipience/M|incise/XGNVDS|incisor/MS|inciter/MS
inclusive/YP|incommode/GD|incomplete/YNP|incondite|inconstant/Y|incrassate|incubation/M|inculcate/DSGNV|incunabula|incurable/MS|incurrent|incurvate|ind|indelibly|indene/S|indexer/M
indicate/XDSGNV|indicatory|indictee|indie/S|indigene|indignant/Y|indigotin/S|indium/M|indolent/Y|indophenol|inducer/M|induction/MS|indulgence/SM|induna|indusium|industry/SM
inebriate/MGNDS|inedible|ineffably|ineloquent|inert/YP|inertness/M|inevasible|inexact/Y|infamous/P|infanta|infatuate/DSXGN|infected/U|infer/SB|inferred|infiltrate/X|infinity/SM
inflame/DSG|inflation/EM|inflator/S|infliction/MS|informed/U|infract/GSD|infusorian/S|ingle|ingot/SM|ingratiate/GNDS|ingroup/S|inhalation/MS|inherency|inhibit/GVSD|inhuman/PY|inimical/Y
iniquitous/YP|initialism|initiate/XMGNVDS|initiator/MS|injection/SM|injured/U|ink/M|inkiness/M|inkwell/MS|inly/R|inn/SGMRJ|inner/P|innervate/GNDS|innit|innocent/MYS|innovation/M
innoxious|inoculant|inoculum|inositol/S|inquire/ZGDR|insalivate|insatiety|insertion/AM|inshore|insidious/YP|insipidity/M|insistence/M|insnare|insolence/M|insomniac/SM|insouciant/Y
inst/B|installer/UM|instant/MRYS|instead|instr|instrument/MDSG|insufflate/NX|insulate/GNDS|insulin/M|insurance/SM|insurgence/SM|int/X|integral/SMY|integrate/AEVNGSD|intemerate|intendant
intensity/S|intention/MDS|inter/ESL|interblend|intercept/GVMDS|interfere/GDRS|interflow|interim/M|interj|interlace/GDSL|interlay|interline/GDSJ|interlope/ZGDRS|interments|internal/SY|internet
internship/MS|interphone/S|interred/E|interring/E|interstice/MS|intertidal|interval/SM|intervene/GDRS|interwork|intestate|intifada|intimation/M|intine|intonation/M|intoxicant/SM|intramural
intricacy/SM|intrigue/DRSMZG|introject/GDS|introrse|intrude/DRSZG|inundation/M|invade/DRSZG|invariance|inveigh/GD|invent/ASGVD|inventor/MS|invert/SMDRZG|invest/ASDGL|investor/SM|inviscid|invite/DSMG
invocate/V|involucre/S|involution/M|involved/U|inwardness/S|iodide/SM|iodoform/S|ion/USM|ionization/UM|ionone|iota/MS|iracund|irascibly|ireful/Y|iridaceous|iridescent/Y
iridosmine|iritis|iron/MDRSG|ironed/U|ironing/M|ironmonger/S|ironstone/M|ironwork/ZMRS|irradiate/DSGNV|irreligion/S|irrigation/M|irritate/DSXGNV|irrupt/DGVS|isallobar|ischia|isl
islet/SM|isobarism|isocracy|isodynamic|isogloss|isolation/M|isomerize|isometrics/M|isomorphic|isonomy|isopleth|isostatic|isothermal/Y|isotopic|isotropic|issuable
issued/U|istle|italicize/GDS|itchy/RPT|iterable|iterator/S|itinerant/SMY|iv/U|ix|izzard|jabbed|jabbing|jacal|jacinths|jackass/MS|jacket/SMD
jackknife/MGDS|jackpot/MS|jacksmelt/S|jacobus|jadedness/M|jagged/TPRY|jaguar/SM|jailbreak/SM|jalap|jam/SM|jambeaux|jamming/U|jane|janitor/SM|japanned|japonica/S
jargon/M|jarosite|jasmine/SM|jaundiced/U|jaunty/RPT|jawbone/DSMG|jay/SM|jaywalker/M|jazzman|jealous/PY|jebel|jeez|jejunal|jell/DSG|jelly/GDSM|jellyroll/SM
jenny/SM|jequirity|jerk/MDSG|jerkwater|jerry|jess|jet/SM|jetted|jetty/SM|jewelfish|jezebel/S|jibber|jiffy/SM|jigged/A|jigging/A|jihad/SM
jilt/MDSG|jingle/DSMG|jingoism/M|jinn|jipijapa|jitters/M|jivey|job/SM|jobbing|jobshare/S|jockey/SGMD|jocoseness/M|jocund/Y|joey/S|jogging/M|johnny/SM
joinder|jointed/U|jointworm/S|joker/M|jokiest|jollify/XN|jolly/TGPDRSM|jongleur/S|jornada|joss/S|jotted|jounce/MGDS|journalism/M|journalize|journeymen|jouster/M
jowl/MS|joyful/YP|joyless/PY|joyridden|joyrode|jubbah|jubilate/GNDS|judgmental/Y|judicatory/SM|judicious/IYP|judoka|jugful/MS|juggins|jughead|jugum|juiciness/M
jujube/MS|julienne|jump/MDRSZG|jumpsuit/MS|junco/SM|jungle/MS|juniority|junket/MDJSG|junkyard/MS|jural|juridic|juror/SM|jurywoman/M|just/UYPT|justified/U|jut/SM
jutty|juvenile/PSMY|juxtapose/DSG|kHz|ka|kabbalism|kabuki/M|kagu|kail/S|kaiser/MS|kaka|kale/M|kalends|kalif/S|kalpa|kamacite
kamikaze/MS|kanaka|kanzu/S|kaon/S|kappa/SM|karat/SM|karmic|karstic|karyosome|kasher|katabolism|katydid/SM|kayak/SMDRG|kazoo/SM|kea/S|kedge
keel/MDSG|keen/MDRYSTGP|keeping/M|keffiyeh|keitloa|kelpie|ken/SM|kennel/SGMD|kenosis|kentledge|keramic/S|kerbstone/S|kermes|kernel/SM|kerplunk|ketch/MS
ketogenic|ketosis|kettleful|keybinding/S|keycard|keypad/SM|keystone/MS|kg|khan/MS|kheda|kiang/S|kibbutznik/S|kibitzer/M|kickback/SM|kickoff/MS|kickstart
kidder/SM|kiddo/SM|kidnapping/MS|kielbasa/MS|kif|killdeer/SM|killing/M|kilobit/S|kilocycle/SM|kiloliter/MS|kilopascal/S|kilt/MDRS|kimono/MS|kindless|kindness/UM|kine/S
kinetic/S|kinfolks/M|kingcraft|kingfisher/M|kingly/RTP|kingwood/S|kinkily|kino/S|kinsmen|kip/SM|kirigami|kirtle/S|kiss/MDRSBZG|kissogram/S|kith/M|kitted
kittiwake/S|kiva|klatch|kloof|klutziness/M|kn|knapped|knar|knawel/S|kneecap/SM|kneeing|knell/SGMD|knife/DSMG|knitter/SM|knob/MS|knobkerrie/S
knockdown/SM|knockwurst/SM|knot/US|knottiness/S|knout/S|knowledge/M|knuckle/DSMG|knur/Y|koan/S|koel|koine/S|kolkhoz/S|koodoo/S|kooky/TPR|kopje/S|kos/S
kowtow/GMDRS|kraft/S|kremlin/S|krill/M|krone/RM|krooni|krypton/M|kudos/M|kulak/S|kumquat/MS|kurrajong/S|kvass/S|kwacha/S|kyanize|kymograph|l/SDXTGJ
labarum|label/ASDG|labia|labile|labiovelar|laboratory/SM|labrum|laccolith|laceration/M|lachrymal|lackaday|lacquey|lacrosse/M|lactary|lactic|lactoscope
lacunae|lacunate|lad/SGMDNJ|laddish/P|ladino|ladybug/MS|ladyship/MS|lagena|lagger|lagomorphs|laical/Y|lair/MS|lake/MRS|lakhs|lam/SM|lambada/MS
lambdoid|lambkin/SM|lambswool|lamellae|lameness/M|lamented/U|laminae|lamination/M|laminous|lamp/MS|lamplight/MRZ|lampoonist|lampshade/SM|lance/DRSMZG|lancet/SMD|land/MDRSGJ
landfill/MS|landlady/SM|landloper|landman|landmine/S|landscape/MZGDRS|landsman/M|lane/MS|langrage|languet|laniary|lankiness/M|lanneret|lantana/S|lanthorn|laparotomy/S
lapful/S|lapillus|lapping/S|lapsus|larboard/SM|larceny/SM|larder/M|large/RSPMYT|larghetto|lariat/SM|larkspur/SM|larum|larvicide/S|laryngitis/M|larynx/M|lashing/M
lasso/SMDRG|lat/S|latchkey/SM|lateen/SR|latent/Y|laterite/S|lath/MDRSZG|lathi/S|latices|latish|latte/RSM|lattice/MDS|laudable/P|laudatory|laughing/MY|launce/S
launder/DRZGS|laundromat/MS|lava/MS|lavaliere/SM|lavatory/SM|lavish/PTGDRSY|lawbreaker/SM|lawgiver/MS|lawmaking/M|lawnmower/SM|lax/TRYP|laxness/M|layer/CSM|layman/M|layover/MS|laywoman/M
laze/MGDS|lazulite|lb/S|lead/MDNRSZG|leadership/SM|leaf/MDSG|leaflet/GMDS|leak/MDRSG|leal|leap/MDRSZG|learnable|least/M|leathern|leathery/P|leavening/M|lebkuchen
lect|lector/S|lecythus|lee/RSMZ|leer/MDG|leery/RPT|left/MRST|leftover/SM|legalism/MS|legality/SM|legatee/MS|legged|leghorn/MS|legion/SM|legitimate/DSYGN|legmen
leguminous|lei/SM|leister|leitmotif/MS|lemma/S|lemniscate|lemonade/SM|lemur/SM|lender/M|lenience/M|lenitive|lent|lenticular|lentil/MS|leonine|leper/SM
lepidote|leprechaun/MS|leprous|leptonic|lesion/MS|lessen/GD|letdown/SM|letterbomb/S|letterhead/MS|lettuce/MS|leucite|leucoma|leukocyte/MS|lev|levee/SM|leverage/CDSG
levier/M|levitate/DSGN|levogyrate|levy/DRSMZG|lewisite|lexicog|lg/H|liaise/GDS|liard|libeccio|libeler/M|liberalism/M|liberation/CM|libertine/MS|libidinous/YP|librettist/MS
license/BMGDRS|licentiate/SM|lichenin|licitness/S|lidded|lie/SM|liegeman|lierne|life/MZR|lifeless/YP|lifelong|lifespan/S|lift/MDRBSZG|ligation/M|light/CASTGD|lighter/SM
lightface/MD|lightless|lightproof|lightyear|lignify|ligule|likeness/UM|likker|liliaceous|lily/SM|limber/UDSG|limbo/SM|limekiln/S|limescale|limicoline|limit/CSZGDR
limn/DRSZG|limonene/S|limp/MDRYSPTG|limpidness/M|limy/RT|linchpin/SM|line/MS|linear/Y|linebacker/MS|lineman/M|lineolate|linesmen|lingcod/S|lingering/Y|lingua/S|linguist/SM
lining/M|linkman|linn|linoleum/M|lint/MDRSG|linty/TR|lionfish|lip/SM|lipocaic|lipoma/S|lipotropic|lipread/GRS|lipsynch|liquesce|liquidity/M|liquor/MDGS
lisp/MDRSZG|listel|listeria|listserver|litchi/MS|literal/SMYP|literality|literatim|lithe/RPYT|lithiases|litho|lithol|lithomarge|litigant/SM|litigious/PY|litter/MDRSZG
little/MTRP|liturgical/Y|lituus|livebearer|livelong/S|liver/S|liverwurst/M|livestock/M|lividness/S|lix/K|ll|ln|load/UADSG|loaf/MDRSZG|loamy/TR|loanword/MS
loathing/MY|loaves|lobbed|lobbyer|lobectomy/S|lobo|lobscouse/S|local/SMY|locator/MS|lock/MDRSBZG|locker/M|lockout/MS|lockup/MS|locomotion/M|locular|locus/M
lode/MS|lodge/DRSJMZG|lodgment/ES|loftily|logan|logged|logging/M|logical/PY|logicize|logistical/Y|logo/MS|logography|logorrhea/S|logrolling/M|loin/MS|loiterer/M
lolly/S|loment/S|loner/M|long/KDSTG|longbow/MS|longeron|longhand/M|longing/MYS|longship|longtime|looby|lookalike/MS|loom/MDSG|loop/MDRSZG|loose/UDSTG|lop/S
lopped|lopsided/YP|loran|lordly/TPR|lore/M|loricae|loris/MS|lose/ZGRSBJ|loss/MS|lota/S|lottery/SM|loud/NRYTP|loudmouths|loughs|loup|louse/CDSG
lousy/TPR|louver/MDS|lovage/S|loved/U|loveliness/M|lovemaking/M|lovesome|lowborn|lowdown/M|lowering/Y|lowland/SZMR|lowly/TPR|loxodromic/S|loyalist/SM|lozengy|lube/MGDS
lubricate/DSGN|lubricity/M|lucent/Y|lucidness/M|luciferous|luckless|lucre/M|luculent|ludo|luffa/S|luggage/M|lughole/S|lugworm/S|lullaby/SM|lumber/MDRZGS|lumberman/M
lumbricoid|luminal|luminesce|luminosity/SM|lummox/MS|lumpfish|lumpy/TRP|lunate/NX|luncheon/SM|lune|lunge/SM|lungworm|lunk|lunulate|lupus/M|lurdan
lurgy|luscious/PY|lushy|lusterware/S|lustily|lustrate/GNDS|lutanist/SM|luteolin|luthern|luxe|lv|lx|lxix|lychnis/S|lying/M|lymphocyte/SM
lyncher/M|lyophilic|lyre/MS|lyricism/M|lyse/S|lysis|lyssa|m/KAS|macabre|macadamize/GDS|macaronic/S|mace/MS|macerator|machinator/S|machismo/M|mackerel/SM
macle|macrophage/S|maculate/DSGNX|madame/M|madder/MS|madness/M|madrasahs|madrono/S|madwort/S|maestoso|mafiosi|magdalen/S|maggoty|magician/SM|magistery|magma/SM
magnesite/S|magnified/U|magnon|magus/M|maharishi/SM|mahout/MS|maidenhair/M|maieutic|mail/BJMDRSZG|mailer/M|mailmen|main/MYS|mainline/MGDRS|mainspring/MS|maintop/SM|majordomo/MS
majority/SM|make/UAGS|makeshift/SM|makings/M|malacology|maladroit/PY|malaise/M|malarial|male/MPS|malicious/PY|malignant/Y|malingerer/M|mallei|malleus/S|malodor/S|maloti
maltha/S|malty/TR|malvoisie|mamba/SM|mamma/M|mammalogy/S|mammilla|mammogram/MS|mammonist|manage/ZGDRSL|manageably/U|managerial/Y|manat|mandala/SM|mandatory|mandola/S
mandragora|manducate/GDS|manganate/S|mange/DRMZ|manginess/M|mangonel|manhandle/GDS|manhunt/SM|manic/SM|manicurist/MS|manifesto/SM|manille|mankind/M|manly/UTR|mannequin/SM|mannerless
mansard/MS|manta/SM|mantilla/SM|mantle/EGDS|mantua/S|many/M|manzanita/S|mapmaker/SM|mapping/S|mar/SY|maraca/MS|marathon/SMRZG|maravedi|marbly|marcelled|marcher/M
marchland/S|maremma|margarite|margin/MS|margravine|marigraph|marinade/DSMG|marine/MZRS|marital/Y|marka|marker/MS|marketeer/SM|markhor/S|marksman/M|markup/MS|marmoreal
maroon/MDGS|marquess/MS|marquis/MS|marred/U|married/SM|marrowbone/S|marsh/MS|marshland/SM|marsupia|martellato|martian/S|martini/SM|marvel/MDGS|mascara/GMDS|masculine/SPMY|masher/M
masochism/M|mason/SM|masquerade/DRSMZG|massage/DSMG|masseuse/MS|mast/MDS|master/ADGS|masterly/P|masthead/MS|masticator|mastitides|mat/SZGMDRJ|matchboard/S|matcher|matchup|matelote/S
maternal/Y|matiest|matins/M|matriarchy/SM|matron/MYS|matronly/P|matting/M|maturate/GNDS|matureness/S|matzoh/M|mauger|maun|mausoleum/SM|maverick/SM|mawkish/PY|maxilla/M
maxim/SM|maxwell/S|maybe/SM|mayhap|mayonnaise/M|mayoress/MS|mayweed/S|mazurka/MS|mdse|meadowland|meager/PY|mealiness/M|mealybug/SM|meaningful/PY|meanness/M|meany/SM
measurable/U|meatball/MS|meatloaf/M|mech|mechanics/M|meddle/ZGDRS|media/SM|mediant/S|mediation/AM|mediatory|medicament/M|medicinal/Y|medieval/Y|mediocrity/SM|meditative/YP|mediumism
medlar/S|medullary|meed/M|meerschaum/SM|meetup/MS|megabuck/S|megacycle/SM|megafauna|megahertz/M|megaliths|megapascal/S|megastar/S|megillah|meh|meiotic|melamed
melanic|melanite|melanoses|melaphyre|melic|meliorate/GNVDS|mellow/PTGDRYS|melodic/S|meltdown/SM|melton|member/EAS|membrane/SM|meme/MS|memoir/MS|memorable/P|memorized/U
menace/MGDRS|menagerie/MS|mendacious/YP|mender/M|mending/M|menhaden/M|meninges|meniscoid|menopausal|menses/M|menstruum|mentalist/SM|mentor/MDSG|meperidine/S|mercerize/GDS|merchant/MBS
merciful/UPY|mercurate|mercy/SM|meridian/MS|meristem/S|meriting/U|merlin/S|mermen|meronym|merrily|merrymaker/MS|mescaline/M|meseems|mesentery/S|meshugah|mesial
mesmerism/M|mesmerizer/M|mesoblast/S|mesoglea|mesomorphs|mesosphere/SM|mesothorax|mess/MDSG|messenger/SM|messianic|messmate/SM|mestee|meta|metabolite/SM|metacarpus/M|metalloid
metameric|metanoia|metaphoric|metaphrast|metastases|metathetic|meteoric|meter/GMD|methadone/M|methinks|methodical/YP|metis|metralgia/S|metritis/S|metronomic|metropolis/MS
mew/SGMD|mezereon/S|mezuzot|mezzotint/RS|mfr/S|mi/MNX|miasmic|mice|micro/SM|microbial|microburst|microcline|microcopy/S|microfilm/GMDS|microgram/S|micrometry
microphone/SM|micropyle/S|microseism/S|microtome/S|microwave/DSMGB|mid|midday/M|middlebrow/SM|middlemost|midfield/RZ|midi/MS|midlife/M|midpoint/MS|midsection/MS|midsummer/M|midweek/MYS
midwinter/M|miff/DSG|might/SM|mighty/TRP|migrainous|mikado/MS|mikveh|mil/SZMR|mildew/SMDG|mile/MS|milestone/MS|miliary|militancy/M|militarist/SM|militiaman/M|milker/M
milkman/M|milkweed/SM|millage/M|millennial/MY|millepore|millet/M|millibar/MS|milliliter/MS|milline/RSZ|million/HSM|millionths|millpond/SM|millstream/MS|milometer/S|milt/MDRSG|mimicking
min|minatory|mincing/Y|mindless/YP|mineable|mineral/MS|minestrone/M|mingle/DRSG|minibike/SM|minima|minimality|minimus|miniskirt/MDS|minivan/MS|minke|minority/SM
minstrelsy/M|minty/RT|minuscular|minutemen|minx/MS|miosis|miraculous/YP|mirepoix|mirth/M|miry/RT|misadvize|misbecome|misbelief|miscarry/GDS|mischief/M|miscible
miscreant/SM|misdeal/GMS|misdefine|misdirect/SDG|misdoing/M|misemploy|misericord|misfield|misfitted|misgive/JGS|mishandle/DSG|mishit/S|mislabel/GSD|misleading/Y|misnomer/MS|misogamy/M
misogyny/M|misprint/GMDS|misreading/M|misreport/MDGS|missend|missilery/M|missive/MS|misspend/GS|misstate/GDSL|missy/S|mistake/BMGRS|misthrew|mistime/GDS|mistook|misvalue|miter/MDG
mitigation/M|mitosis/M|mitral|mitzvah|mixer/M|mize|mizzensail|mkt|mnemonic/MS|moan/MDRSZG|mob/CS|mobile/MS|mobster/SM|mocker/M|mod/STM|modding
modeler/SM|modern/MYPS|modernizer/M|modicum/SM|modifier/M|modish/YP|modularity|modulation/CM|modulatory|modulus|mogul/SM|moidore|moist/XTPNRY|moisture/M|moke/S|molality
mold/MDRBJSZG|moldiness/M|molecular|moleskin/SM|molester/M|mollusk/SM|molter/M|mom/SM|momentum/M|monachal|monandrous|monarchal|monarchism/M|monarchy/SM|monastery/SM|monatomic
monde|money/SMDR|moneywort/S|mongoes|mongoose/MS|moniker/SMD|monistic|monitorial|monkey/MDGS|monkhood|monoacid|monodic|monody/SM|monogamy/M|monogenic|monographs
monoicous|monologist/SM|monoploid|monopoly/SM|monostome|monotheist/SM|monotonic|monoxide/MS|monsignor/SM|monstrance/ASM|montane|months|moo/SGMD|moodily|moonbeam/MS|moonless
moonlit|moonseed/S|moonshot/MS|moonwort/S|moorfowl|moorwort/S|mopboard/S|mopey|mopped|moquette/S|moral/SMY|moralistic|morass/MS|morbidezza|morbilli|mordancy/M
moreen|moreover|morgen/S|morn/MJSG|moronic|morph/GD|morphia/M|morrow/MS|mortal/MYS|mortgagor/MS|mortifying/Y|morula|mosasaur|mosque/MS|mossback/SMD|most/MY
motel/SM|mother/MDYSG|motherhood/M|motherwort/S|motif/SM|motioned|motivate/CDSG|motivator/SM|motley/MS|motocross/MS|motorboat/GMS|motorcycle/DSMG|motorize/DSG|mottle/GDS|mouflon/S|mounted/U
mountings|mourner/M|mouse/DRSMZG|mousetail|mousiness/M|mousy/PTR|mouthiness/M|mouths|mouton/M|movably/A|mover/AM|moving/U|moxa|mp|mtg|muchness/S
muck/MDRSG|mucky/TR|mucosa/S|mud/M|muddle/MGDRS|mudflap/S|mudlark/S|mudskipper/S|mudstone|muff/MDSG|mufti/SM|mugger/MS|muggle/MS|mugwumpery|mujik/S|mulberry/SM
mulish/PY|mullah/M|mulley|mullion/SMD|multicolor/D|multifid|multipara|multiparty|multiple/MS|multiplier/M|multistage|multitude/SM|multiverse/SM|multivocal|mumble/JMZGDRS|mummer/MS
mummy/SM|munch/ZGDRS|mundane/PSY|muniment/S|muon/S|murder/ZGMDRS|muricate|murkily|murphy/S|murrey|musaceous|muscat/MS|muscovado|museum/MS|mushy/PTR|musicality/M
musk/M|musketeer/MS|muskmelon/SM|muslin/M|mussily|must/MRSZ|mustard/M|muster/GMD|musty/PTR|mutably|mutant/MS|mute/MYTGDRSPB|mutilated/U|mutinous/Y|mutter/ZGJMDRS|mutualism
mutuality/M|muzak|muzzle/DSMG|my/C|myasthenia|mycelium/K|mycol|mycorrhiza|mydriatic|myelitis/M|myiasis|myocardia|myocardium/S|myologist|myopically|myotonia/S
myriapod/S|myrmidon/MS|myrtle/SM|mystagogy|mystic/SM|mystify/CDSGN|mythic|mythicize|mythologer|myths|naan/S|nabob/SM|nacreous|naevus|nagged|nagware
nail/MDRSG|naira/S|naivete/M|naker|named/U|namesake/SM|nankin|nanometer/S|naos|napery/S|naphthous|napless|nappy/TRSM|narcissist/MS|narcose/S|narghile/S
narky|narthex/S|nasality/M|nascency/S|nasty/PTR|natation|natatory|nationhood/M|nativist/S|natron|nattiness/M|naturalism/M|naturals|naturist/S|naughty/PTR|nauseam
nautilus/MS|nave/MS|navicular/S|navigate/DSGN|navvy/S|naysayer/MS|neap/MS|nearness/M|neatness/M|nebula/M|nebulize/R|neckcloth|necklace/MGDSJ|neckwear|necropolis/MS|necrosis/M
nectareous|need/MDSG|needle/MGDRS|nefarious/YP|negation/M|negativist/S|negatron|negligee/MS|negligible|negotiant/S|negotiator/MS|negus/S|nelly|nematode/SM|neocon/SM|neodymium/M
neolith|neologism/SM|neomycin/S|neoplasm/MS|neoprene/M|neoterize|nepheline|nephogram|nephralgia|nephritic|nephron/S|nepotism/M|neral|neritic|nerveless/YP|nervine
nervy/TPR|nest/BMDSG|netball|netter/S|netty|neural/Y|neuritis/M|neurogenic|neuropathy|neut|neutralist/SM|neutrophil/S|nevi|newborn/SM|newlywed/SM|newsboy/SM
newsflash/S|newsletter/MS|newsmonger/S|newsreader/S|newsweekly/SM|newsworthy/P|next/M|ngwee|nibbler/M|niceness/M|nickel/MS|nickelous|nicotiana|nictitate/DSGN|nidifugous|niello
niffy|niggard/SMY|niggerhead|nigh/RT|nightdress/MS|nightie/SM|nightlight/S|nightrider/S|nightstand/SM|nigrify/GDS|nihilism/M|nimbi|nimrod/MS|ninefold|nineteen/SMH|ninetieths
niobic|nipa/S|nippiness/M|nirvana/M|nit/SMR|nitpicker/M|nitration/M|nitrify/CNGDS|nitroso|nitwit/MS|no/SM|nobelium/M|noblemen|noblewomen|noctule|nocuous/IY
nodding|nodi|nodule/MS|noesis|nogging/S|noiseless/PY|noisily|noisy/PTR|nomad/SM|nomadize|nombril/S|nominal/Y|nominate/ACGNDS|nominator/CSM|nomology|nonage/MS
nonagon/S|noncoital|noncurrent|nondrug|nonego|nonesuch/MS|nonevent/MS|nonfarm|nonfiction/M|nonflying|nonjoinder|nonjuror|nonlinear|nonlogical|nonmember/MS|nonmotile
nonorganic|nonplussed|nonprotein|nonreceipt|nonrigid|nonscoring|nonsked|nonsmoking|nonstick/G|nonsuit|nonswimmer|nontaxable|nontenured|nonunified|nonviolent/Y|nonvoting
nonwoven|noodlehead|noon/MS|noose/SM|norm/MDS|northbound|northerner/M|nosebag/S|nosedive/DSMG|nosh/MDRSZG|nosography|nostalgia/M|nostoc/S|nostrum/MS|notable/SM|notarize/GDS
notational/CF|note/FCSDG|notepad/S|nothing/PSM|noticeably/U|notional/Y|notornis/S|nougat/MS|noun/KMS|nous/S|novation|novelistic|novelty/SM|novice/MS|now/M|nowhither
nu/SM|nubble|nubility|nuclease|nucleic|nucleolus/M|nucleus/M|nudge/GDSM|nudism/M|nudnik|nuisance/MS|numb/ZTGPDRYS|numbered/U|numbing/Y|numerable/IC|numerate/XGNDS
numerical/Y|numerous/PY|numis|numskull/MS|nuncio/SM|nunnery/SM|nursemaid/MS|nurseryman/M|nurture/DRSMZG|nutbrown|nuthatch/MS|nutmeg/SM|nutrilite|nutritive|nuttily|nutwood
nybble/S|nylghau/S|nympha|nymphean|nympho/S|nystatin/S|oaf/SM|oakum/M|oarsman/M|oarswomen|oat/SMN|oatmeal/M|obbligato/MS|obduracy/M|obeahs|obeisant
obelus|obeyer|obi/SM|object/SGVMD|objet|oblation/M|obligati|obliger|oblique/DSMYP|obloquy/M|obnubilate|obolus|obscene/RYT|obscurity/SM|obsequious/PY|observable/S
observed/U|obsession/SM|obsidian/M|obsolete/YGPDS|obstet|obstetrics/M|obtain/DRBLGS|obtest|obtuseness/M|obvert|obvious/PY|occas|occident/S|occiput/S|occult/MYPS|occupancy/SM
occur/AS|ocean/SM|oceangoing|ocelot/MS|ochery|ocotillo/S|octachord|octahedra|octal|octane/MS|octantal|octave/MS|octillion/H|octoroon|octuple|oculist/SM
odalisque/SM|oddment/SM|odea|odiousness/M|odorless/Y|oecology|oenomel|oeuvre/MS|offal/M|offended/U|offensives|offeror|official/MYS|officiant/SM|officinal|offish/YP
offprint/SM|offshoot/MS|offspring/M|often/TR|ogee/D|ogle/MZGDRS|ogress/MS|ohmic|oi|oilbird/S|oilcup|oilman|oilskins/M|ointment/SM|oke|oldie/SM
oldwife|oleaginous|olecranon|oleo/M|olfactory/SM|oligarchic|oliguria/S|olivenite|oloroso|omber|omega/SM|omicron/MS|omission/MS|ommatidium|omnipotent/Y|on/Y
onanist/S|oncogene/SM|oncologic|oncoming|onion/M|onlooking|onshore|onstage|onus/MS|oocyte/S|oogenesis|ooh/GD|oologic|oomph|oosperm|ooze/MGDS
opah|opaqueness/M|opencast|openwork/M|operably|operatic|operative/SMY|operon|ophiolatry|ophthalmic|opiate/SM|opium/M|oppidan|opposed/U|oppugn/SGD|opt/SGD
optician/SM|optimality|optimistic|optimum/SM|optometry/M|opus/MS|ora|oral/MYS|orangeade/MS|orangy|oratorical/Y|orbicular/Y|orbital/SM|orcein|orchardman|ord
ordeal/SM|orderings|ordinal/SM|ordines|ordonnance|orectic|organdy/M|organicism/S|organist/MS|organize/AESDG|organon/S|organza/M|orgiastic|oriel/MS|orificial|origan
originate/DSGNV|oriole/SM|ormolu/M|ornate/YP|ornis|ornithol|orogenic|orography|orphan/SMDG|orpiment/S|ort/S|orthoclase/S|orthopter|os/S|oscitant|osculate/DSXGN
osier/MS|osmium/M|osmotic|ossein|ossific|ossuary|osteology|osteopaths|osteotomy|ostler/S|ostracism/M|ostracon|otherness/S|otitis|otolith|otter/MS
oubliette/MS|ouphe|ousel/S|outage/SM|outbargain|outboast/DSG|outbreak/MS|outcast/MS|outcrop/MS|outcry/SM|outdid|outdone|outdraw/GS|outfall/S|outfit/SM|outflank/GSD
outfought|outgoes|outgrowth/M|outgun/S|outhit/S|outlaid|outlast/DSG|outleap|outlive/GDS|outmost|outperform/GSD|outpoint/DGS|outpouring/M|outputted|outrageous/YP|outrank/GDS
outridden|outright|outrunning|outsell/GS|outshone|outsider/M|outsoar|outspeak|outstare|outstrip/S|outtake/MS|outvote/GDS|outwash|outwit/S|outwore|ouzel/S
ovarian|ovary/SM|ovenbird/SM|overabound|overarch/DSG|overawe/DSG|overblouse|overbook/DGS|overbuild/SG|overbuy/GS|overcheck|overcoat/MS|overcool|overdid|overdone|overdraw/GS
overdrive/SM|overdue|overexcite/LBDSG|overexpand|overfeed/GS|overflight/MS|overfond|overground|overhand/MDS|overhasty/P|overheard|overissue|overlaid|overlapped|overlay/GSM|overload/GMDS
overly/SG|overmatter|overmodify|overpass/MS|overplus/S|overprint/SMDG|overproud|overreach/GDRS|override/MGS|overripe/M|overrule/GDS|overseen|oversew/GSD|oversharp|overshot|overskirt/S
oversold|overspent|overstrain/DGS|overstride|oversupply/GDS|overtake/GS|overthrew|overtook|overtrade|overture/MS|overvalue/DSG|overword|overwrote|oviform|oviposit|ovulation/M
ow|owlish/Y|ownership/SM|oxalis/S|oxcart/SM|oxidase/S|oxide/MS|oxpecker|oxycephaly/S|oxygenic|oxymoron/M|oxytocic|oyster/GSM|ozone/M|ozonize|pH
pace/MZGDRS|pacesetter/SM|pachisi/S|pacifism/M|package/AGDS|packet/MS|paction|padded|paddlefish|pademelon/S|padrone/S|paeon|paganish|pageant/MS|pageful|paginated/U
pah|pailful/SM|painfuller|paint/SZGJMDR|painted/U|painty|pairwise|pajama/S|paladin/SM|palatinate/MS|palazzo/S|paleness/M|paleolith|paleontol|palestrae|palikar
palindrome/MS|palisade/DSM|palladium/M|pallette/S|palliation/M|pallidness/M|palmaceous|palmette|palmitate|palomino/MS|palpate/DSGN|palpitate/XGNDS|palsy/GDSM|paludal|pamper/DSG|pan/SMD
panada|pancake/DSMG|pancreatic|pandectist|panderer/M|pandour|pane/MS|panegyrize|panelist/MS|pang/MS|panhandle/DRSMZG|panicking|panjandra|pannier/SM|panoptic|panpipes/M
pant/MDSG|pantie/MS|panto/S|pantomimic|pantyhose/M|pap/SM|papal/Y|papaverine/S|paperbark/S|paperclip/S|papery|papillae|papillose|papistical|pappus/S|papule/S
papyrus/M|parable/MS|parade/MZGDRS|paradisiac|parafoil|paragon/MS|parallel/SGMD|paralysis/M|paralyzing/Y|paramatta|paramnesia/S|paramount|paranoia/M|parapet/MDS|parapodium|parataxis
paravane|parcenary|pard|pardonably/U|paregoric/M|parental|parenting/M|parfait/MS|pargetting|pariahs|parimutuel/MS|parkin|parkway/MS|parlay/GMDS|parlous/PY|paroicous
paronymous|parotitis/S|parquetry/M|parrot/GMDS|parsec/MS|parsley/M|partaker/M|partiality/M|partisan/SM|partition/AGD|partner/MDSG|partridge/SM|parve|paschal|pashalik|pasquinade/S
passade|passbook/MS|passenger/SM|passersby|passing/MY|passivize/DSG|passport/MS|pasta/SM|pastelist|pasteurize/ZGDRS|pastiche/MS|pastime/MS|pastoral/MYS|pastose|pasture/DSMG|pataca/S
patchily|patchy/TPR|patellar|path/M|pathfinder/SM|pathogen/SM|pathologic|patience/M|patin|patine|patness/S|patriarchy/SM|patricidal|patrimony/SM|patriotism/M|patrolled
patrology|patronage/MS|patronizer/M|patroon/SM|patten/S|patting|pauldron|pauper/MS|pavan|pavement/MS|pavis/S|pawl/MS|pawnshop/MS|payday/MS|payload/SM|paynim/S
payphone/S|paywall/SM|pd|peaceable|peacetime/M|peacock/MS|peak/MDSG|peanut/MS|peart|peasecod/S|peatmoss|pebble/MGDS|peccable|peccant|peckish|pectin/M
pectoral/MS|peculator/SM|peculium|pedalfer|peddle/ZGDRS|pederasty/M|pediatrics/M|pedicular|pedicure/MGDS|pediment/MDS|pedologist|pedophilia|pee/DRSMZ|peel/MDRSJZG|peen/MS|peephole/MS
peerage/SM|peevish/PY|peg/SM|pegmatite/S|pekan/S|pekoe/M|pelham|pellagra/M|pelletize|pelorus|peltate|pemmican/M|penates|pencil/GMDJS|pendent/MSV|pendulum/MS
penetralia|penguin/MS|penis/MS|penman/M|penname|penni/S|pennoncel/S|pennyworth|penology/M|pensionary/S|penstemon|pentacle/MS|pentagonal|pentalpha|pentangle|pentarchy
pentose/S|penuche/M|penumbra/MS|peony/SM|peplos|peppercorn/SM|peppery|pepsin/M|peptidase/S|peptonize|percaline|percentage/SM|perceptive/PY|perch/GMDS|percolator/SM|percussive/Y
pere|peregrine/MS|perennial/SMY|perfected/U|perfidy/SM|perfume/DRSMZG|perhaps|periapt|pericycle|peridot/S|perigon/S|peril/SGMD|perimeter/SM|perinea|periodic|periostea
peripheral/MYS|periphery/SM|periscope/SM|perishable/MS|peristyle/SM|peritoneum/MS|perjure/DRSZG|perk/MDSG|perlite|permafrost/M|permanent/SMY|permeable|permissive/PY|permitted|peroxidase|perplexed/Y
perron|persimmon/SM|persistent/Y|personable/P|personage/MS|perspex|perspire/GDS|pert/RYPT|pertinence/M|perturb/DGBS|perturbing/Y|perusal/MS|pervasion/S|pervious/YP|pesewa/S|peso/MS
pessimist/SM|pester/ZGDRS|pestle/MGDS|petabyte/MS|petaloid|petcock/SM|pethidine|petit|petitioner/M|petroglyph|petroleum/M|petrology/M|petted|pettily|pettitoes|petulant/Y
pewee/SM|pf|phaeton/MS|phalli|phallism|phanerogam/S|phantom/SM|pharyngeal|phaseout/SM|phatic|phenacaine|phenazine|phenformin|phenol/MS|phenom/MS|phenoxide
pheromone/MS|phil|philibeg|philol|philology/M|phish/ZGDR|phlebitis/M|phlegm/M|phloem/M|phlox/M|phobic/MS|phoenix/MS|phonecard/S|phonetic/S|phonetics/M|phonic/S
phonogram/S|phonon|phooey|phosphate/MS|phosphene|phosphor/MS|photoflash/S|photogene|photomap|photomural|photopia|phototype|phototypy|phrasal|phycology|phyle/S
phyllode/S|phylogeny/M|physical/MYS|physicist/SM|physics/M|physiology/M|physiotype|piacular|pianissimo/SM|pianoforte/SM|piazza/MS|pic/SM|picaresque|piccaninny/S|piceous|picker/M
pickings/M|pickup/MS|picnicker/SM|picrotoxin|piddly|piebald/MS|piecework/MRZ|pieing|piercing/MY|pietist|piffle/MG|pigeonwing|piggin|piggy/TRSM|piglet/MS|pigskin/MS
pigweed/S|pikeperch|pilaster/MDS|pileate|pileum|pilfer/ZGDRS|pilgrim/MS|piliferous|pillage/MZGDRS|pillion/MS|pillow/GMDS|pilotage/S|pilpul|pimp/GMDYS|pin/SM|pincer/MDS
pinchpenny|pine/AGDS|pineta|pinfeather/SM|pinguid|piniest|pinkeye/M|pinko/MS|pinnate/DYN|pinnule/S|pinon/MS|pinspotter|pintail/S|pinup/MS|pinxit|piosity
pipage/S|piper/M|piperonal|piping/M|pipped|pipsqueak/SM|pique/MGDS|pirana/S|piratical/Y|pirogue/S|piscator|piscine|piso|pistachio/SM|pistillate|piston/SM
pitapat/SM|pitcherful/S|pitchstone/S|pitfall/SM|pithily|piths|pitiful/YP|piton/MS|pitted|pity/GDSM|pix/M|pixie/MS|pizza/MS|pizzicato/M|pkt|placard/SMDG
placatory|placed/U|placeman|placenta/SM|placet|placings|plagal|plagiarize/DRSZG|plague/DSMG|plainchant|plainness/M|planarian/S|planet/SM|planetoid/S|planimetry|plankton/M
planning/S|planospore|plantation/MS|planting/M|plash/MDSG|plasmagel|plasmid/S|plaster/SZGMDR|plastic/SM|plasticize/DRSZG|plat/XGMDNRS|platelayer/S|platina|platitude/SM|platting|plaudit/SM
plausibly|playback/MS|played/U|playground/SM|playlet/S|playpen/SM|playsuit/S|plead/DRZGSJ|pleasance/S|pleasantry/SM|pleb/S|plectra|pledgee|plenarily|plenish|pleopod/S
plethora/M|pleural|pleuron|plexus/MS|pliancy/M|plicate|plinth/M|plodded|plop/MS|plosive/S|plotting|plowboy/S|plowshare/MS|pluckily|plugging/U|plum/MS
plumbery/S|plumbism/S|plume/ECSDG|plump/MDRYSTGP|plunder/SZGMDR|plunk/MDRSZG|pluralism/M|plurality/SM|plush/MRYTP|plutocracy/SM|pluton/S|pm|pneumonia/M|poaceous|poachy|pocketbook/SM
pockmark/MDGS|pod/SM|podding|podiatrist/SM|poetaster/MS|poeticize|pogge/S|pogy/S|poignant/Y|poinciana/SM|pointed/PY|pointsman|poised/U|poisoning/M|pokelogan|pokily
polacre|polarity/SM|polarize/CDSG|poleax/GDS|polemical/Y|polemist|poleward|policemen|policy/SM|polio/MS|polish/ZGMDRSJ|politburo/MS|politic/YS|politicize/CDSG|politics/M|pollack/MS
pollinate/GNDS|pollinize|pollster/SM|polluter/M|polonium/M|polyamide/S|polyandry/M|polychrome/GDS|polyclinic/SM|polyester/MS|polygamy/M|polygon/SM|polygyny/S|polyhydric|polymaths|polymeric
polymerous|polynomial/MS|polyphonic|polytypic|pomade/DSMG|pomiferous|pomp/M|pomposity/M|ponceau|ponder/SZGDRB|ponderous/YP|pone/CS|poniard/MS|pontiff/SM|pontine|ponytail/MS
poodle/SM|poohs|poolside/S|poorboy/M|pop/SM|popery/S|popish|popover/SM|popper/SM|poppy/DSM|popular/Y|populate/ACGDS|populism/M|porch/MS|porgy/SM|porker/M
porno/M|porousness/M|porphyroid|porringer/SM|portable/PMS|portamenti|portend/SGD|porterage/S|porthole/MS|portion/KSGMD|portrait/MS|portrayal/MS|poseur/SM|position/ACKES|positioner/S|positivism/S
positivity/S|poss|possessive/SMYP|posset/S|possie|postage/M|postbox/S|postcode/S|postdoc/MS|poster/M|postern/S|postilion/SM|postlaunch|postpaid|postulate/XDSMGN|posturing/M
postwoman|potability/M|potash/M|potato/M|potboy/S|potent/Y|potentiate/GNDS|pothead/SM|potholder/MS|pothunter/S|potman|potpourri/SM|pottage/M|potting|pouch/MDSG|poult
poultryman|pound/KDRSG|pounder/S|pourparler|pouter/M|pow|powerboat/MS|powerless/PY|pox/MS|ppr|practiced/U|praenomen/S|prancer/M|prank/MS|prat/S|pratincole/S
prau|pray/ZGDRS|preach/DRSZGJL|preadamite|preamp|preappoint|prebendary/S|precarious/PY|precaution/MS|precedence/MS|precentor/S|precious/YP|preclean|preclusive/Y|predaceous|predator/MS
predecease/GDS|predestine/DSG|predictory|prednisone|preemptive/Y|preexist/DGS|prefabbing|prefatory|preference/MS|preferring|prefix/MDSG|pregame/SM|pregnancy/SM|prehominid|prejudiced/U|prelate/SM
prelature/S|preludial|premature/PY|premedical|premiere/MS|premix/GDS|prenatal/Y|prenup/SM|preoccupy/DSG|preowned|prepaid|prepayment/MS|preplanned|prepossess/GDS|prepotency|preppy/TPRSM
preprogram|prerecord/GSD|pres|presbyopic|presbytery/SM|prescient/Y|prescribe/DRSG|preselect/SD|preserve/BDRSMZG|presetting|preside/GDS|preslavery|press/CADSG|pressing/SMY|pressor/AC|pressurize/CGDS
prestress|pretax|pretending/U|preterm|pretest/DGS|pretreat/LD|prettily|pretzel/MS|prevalent/Y|prevenient|prevention/SM|previous/Y|prewar|prey/GMDS|priapism|priced/U
priciest|prickle/MGDS|prideful/PY|priestly/RTP|primarily|primatial|primer/M|primine|primmer|primp/DSG|primus/S|princeling|principle/DSM|printable/U|printhead|printout/SM
priorate|priority/SM|prism/MS|prismoid/S|prissiness/M|priv|privileged/U|prize/MGDS|prob|probate/AMNVS|proboscis/MS|procedure/SM|processed/U|procreant|proctorial|prodigal/MYS
producer/AM|productive/UAY|prof/MS|professed/Y|profitable/U|proforma|profuse/PYV|progenitor/M|progestin/S|prognosis/M|programmer/MS|projectile/SM|projector/MS|prolactin|proleg|prolepses
prolixity/M|prologuize|prom/M|prominent/Y|promise/DRSMZG|promo/M|promote/BDRZGV|promptbook/S|proneness/M|pronounce/DSLG|pronto|prop/MS|propaganda/M|propagate/DSGNV|propeller/SM|propene/S
property/DSM|prophesy/DRSMZG|propjet/S|proportion/B|propped|propretor|proprietor/SM|propriety/SM|propulsion/M|propylite|prorogue/GD|prosaism|proscribe/DSG|prosector|proselyte/DSMG|proslavery
prosodist|prosperity/M|prostatic|prosthetic/S|prostitute/MGNDS|protean|protected/U|protective/PY|protein/SM|protesting/U|prothalmia|protist/S|protocol/MS|protonema|protoplast/S|prototypal
protoxide|protozoan/MS|protrude/GDS|proud/RYTP|provable/U|proven/U|proverbial/Y|providence/M|province/MS|provoked/U|provost/SM|prowl/MDRSZG|proximate/YN|prude/MS|prudery/M|prune/MZGDRS
prurience/M|prussiate|prytaneum|psalmody/S|psaltery/SM|pseud/S|psi/SM|psoriasis/M|psyche/M|psychical/Y|psychoanal|psychology/SM|psychs|pterosaur/S|ptomaine/SM|ptyalin/S
puberty/M|pubescent|public/PMY|publicity/M|puca|pucka|puddle/DSMG|pudendum/M|puerile/Y|puerperium|puffery|pug/SM|pugilist/SM|pugnacity/M|puke/MGDS|pull/ZGMDRS
pulley/SM|pulmonary|pulp/GMDS|pulpiteer|pulsar/SM|pulsator|pulsometer|pumice/SM|punch/MDRSZG|punchbowl|punchy/TR|pung/S|punily|punishing/Y|punkah|punner
punt/ZGMDRS|pupa/M|pupate/DSG|pupiparous|puppetry/M|purchase/DRSMZGB|purebred/SM|pureness/M|purgatory/SM|purify/NDRSZG|puristic|purity/SM|purlin|purplish|purposed/A|purposive/PY
purr/GMDS|purslane/S|pursuer/M|purtenance|purvey/DSG|pus/M|pushbutton|pushily|pushy/TRP|pussy/TRSM|pustular|putamen|putridness/S|puttee/MS|putto|puzzle/MZGDRSL
pvt|pycnidium/S|pygidium|pylon/SM|pylorus/M|pyorrheal|pyramidal/Y|pyre/MS|pyretic|pyridoxine/S|pyrites/M|pyrogallol|pyrolysis|pyromancy|pyromanic|pyrone
pyrostat/S|pyrrhic/S|pyruvate|pyx/MS|q/A|qindarka/S|qoph|qto|quack/GMDS|quad/MS|quadrantal|quadratic/MS|quadrille/XMNS|quadrisect|quadrivium/M|quaff/GMDRS
quagmire/SM|quaint/PRYT|quale|qualify/EGXNDS|qualmish|quant|quantize/D|quark/MS|quartan|quartern/S|quartet/SM|quartz/M|quash/GDS|quaternary/S|quatre|quavering/Y
quean|queen/GMDYS|queenly/RTP|quell/GDRS|quencher/M|querist|query/DSMG|quested/A|questioned/U|queuing|quick/MNRYXTP|quicklime/M|quickstep/MS|quiesce/D|quieten/DG|quietus/MS
quillon|quin/S|quince/SM|quinine/M|quinonoid|quint/SM|quinte|quintic|quintuple/MGDS|quip/MS|quipster/SM|quirk/SMDG|quirt/SM|quite|quitting|quivery
quixotry|quizzer/SM|quizzing|quorate/I|quotha|r/S|rabbin|rabbinism|rabble/LMS|rabies/M|racegoer/S|racemose|rachis/S|racial/Y|racing/M|racket/SMDG
rackety/RT|radarman|radian/S|radiate/DSGNVX|radical/SMYP|radicand|radicle/S|radiograph/ZR|radiology/M|radiomen|radish/MS|radome/S|raffinate|raffle/DSMG|rafting/M|ragbag/M
raggedness/M|raging/Y|ragpicker|ragweed/M|raider/M|railer|railroad/SZGMDR|railwayman|rainband|raindrop/SM|rainmaking/M|rainwater/M|raiser/M|rajahs|raki|rall
ram/SMN|ramie/M|ramjet/SM|rammish|rampageous|ramrod/SM|ramtil|ranch/MDRSZG|ranching/M|rancidity/M|rand/M|ranee/MS|rank/TGJPMDRYS|rankness/M|ransomware|rapeseed/M
rapier/SM|rapped|rappelling|rapport/MS|rapt/YP|rapture/MS|rarity/SM|rash/ZTMRSYP|rasp/GMDRJS|ratafia/S|rate/KXGNDS|ratepayer/S|rathe|ratified/U|ratio/MS|ration/MDG
ratlike|rattan/SM|rattish|rattlehead|rattletrap/SM|ratty/RTP|ravager/M|ravelin|ravin|ravish/DRSZGL|raw/PTMR|rawness/M|raze/GDS|razorbill/S|razzmatazz/M|re/DSMYTGVJ
reachable/U|reader/SM|reading/SM|readoption|real/TMRYPS|realistic/U|realizable/U|realm/MS|ream/ZGMDRS|reap/ZGDRS|rearguard/MS|reasonably/U|reassembly|rebaptize|rebatoes|rebellious/YP
rebirth/M|rebozo|rebuking/Y|recaption|recentness/M|receptor/SM|recidivate|recidivous|reciprocal/SPMY|recitative/MS|reclaimant|recline/DRSZG|recognizor|reconceive|reconvey|recorder/M
recountal|recreant/MYS|rectangle/MS|rectocele|rectorship|rectus|recuperate/GNVDS|recurred|recurvate|recusancy/S|recyclable/SM|redact/SDG|redbird/SM|redbug/S|redd/XTNR|redeemable/U
redemptory|redhead/SMD|redivivus|redness/M|redouble/DSG|redpoll/S|redroot/S|redstart/S|reducer/M|reduction/SM|redundancy/SM|redware|redyeing|reedbuck|reefer/M|reel/UGDS
reenergize|reexchange|ref/SZM|refer/B|referendum/MS|referred|reffing|refilter|refiner/M|refix|reflect/GVSD|reflection/M|reflector/MS|reflow/R|reformist/S|refractory/PSM
refresher/M|refulgence/M|refusal/MS|refutation/MS|reg/V|regalia/M|regardful/E|regear|reggae/M|regime/SM|registry/SM|regnant|regress/MDSGV|regret/SM|regretted|reground
regular/MYS|regulate/CDSGNV|regulator/MS|rehears/GDRS|rehung|reign/MDSG|reimport/G|rein/GD|reinflame|reinstruct|reiterant|rejection/SM|rejuvenate/DSGNX|rel|relation/M|relativism/M
relativity/M|relaxation/SM|released/U|reliant/Y|relieve/ZGDRS|religion/SM|relink/GD|relique|relucent|remain/SGD|remanence|remark/B|remarque|remedy/GDSM|remex|remit/S
remitted|remitting/U|remold/SGD|remorseful/PY|remoteness/M|remunerate/GNVXDS|renascence/S|rendering/M|renegado|renewal/MS|rennet/M|renounce/LDRSG|renovation/M|rent/ZGMDRSB|rentier/S|reorg/MDSG
repair/BZR|reparably|reparatory|repeater/M|repelled|repelling/Y|repenting/U|repertoire/MS|repetition/MS|replant/GSD|replica/SM|reported/Y|repository/SM|repressed/U|reprieve/DSMG|repro
reproval/S|reptant|repudiator/MS|repulsion/SM|reputed/Y|requite/BDRSZG|rerecord/GDS|reremouse|rescind/SDGB|rescreen|reseau/S|reseda/S|resemble/DSG|reserve/BM|reservoir/SM|reshow/G
resident/MS|residua|residuum/M|resilience/M|resinate/GDS|resiny|resistible|resistor/MS|resold|resonance/SM|resorcinol/S|respective/Y|response/MNVRS|responsum|restage|restful/YP
restharrow/S|restrain/BZ|restrict/SDGV|restuff|resummon|resupine|resurgent|retailer/MS|retake/G|retarder/M|rete/B|retiarius|reticle/S|reticule/S|retinal|retinue/SM
retorsion|retract/DBGV|retractor/S|retread/D|retro/MS|retrofire/GDS|retroflex|retrogress/GVDS|retrusion|retune/G|retuse|revaluate|revanchist|revealing/Y|revelation/SM|revelry/SM
revenuer/SM|reverence/DSMG|reverie/MS|reverse/YR|reversion/ZR|revertible|revilement/M|revised/U|revivalism/M|revoice|revolting/Y|revue/MS|revving|rewarm/GSD|rewound|rhapsodize/GDS
rhenium/M|rheometer|rhetoric/M|rheumatic/MS|rheumy|rhinoceros/MS|rhinovirus/MS|rhizoid/S|rhizotomy|rhodium/M|rhomb/S|rhonchi|rhumb/S|rhymester/MS|rhythmic/S|rhyton
riant|ribaldry/M|ribber/SM|ribbonwood|ribwort/S|ricercar|rick/GMDS|rickety/RPT|ricochet/GMDS|rid/SR|riddle/DRSMG|rider/M|ridgeling|ridiculous/YP|riel/S|riffraff/M
rifler/M|rig/SM|rigger/SM|rightism/M|righto|rigidify/DSG|rigor/MS|rill/MDS|rime/MS|rimming|rimy/TR|ringdove/S|ringhals/S|ringlike|ringtail/S|rinse/MGDRS
riotous/PY|ripe/URP|ripeness/M|ripped|ripplet|riptide/MS|rishi|rising/M|risky/RPT|ristra|rite/MS|ritualism/M|riv/ZNR|rivalry/SM|riverbed/MS|riverine
riveter/M|riyal/MS|roadhouse/SM|roadshow/SM|roadster/SM|roam/ZGDRS|roar/ZGMDRS|roaster/M|roband|robbin|robin/MS|robomb|robust/RYPT|rocaille/S|rockabilly/M|rockery/S
rockfall/SM|rockling|rocky/TRP|rodent/MS|roe/SM|rogation/K|roisterer/M|rollaway|rollick/SDG|rollway|romance/MZGDRS|romantic/MS|rompish|rondel/S|rondure|roofer/M
roofless|rookery/SM|roomer/M|roommate/SM|roost/SMDRZG|rootkit/SM|rootstock/S|ropeway/S|rorqual/S|rosary/SM|rosebud/SM|roseola|rosily|rosiny|rostrum/MS|rotary/SM
rotator/S|rotgut/M|rotted|rotter/S|rotunda/MS|roue/MS|roughcast/SG|roughhouse/MGDS|roughrider/S|rouleau|roundabout/SM|roundheel|roundness/M|roundup/MS|roust/SDG|route/ADSG
routine/MYS|rover/M|rowdily|rowdyism/M|rowlock/S|royalty/SM|rt|rubbed|rubbishy|rube/MS|rubellite|rubicund|rubious|rubricate/GNDS|ruby/RSMT|ruckus/MS
rudder/M|ruddily|ruddy/RTP|rudiment/SM|ruefulness/M|ruffian/MYS|rufiyaa|rugged/PTRY|rugging|ruin/MDGSB|ruler/M|rumba/SMDG|ruminate/XGNVDS|rummage/DRSMG|rumor/SMDG|rumpus/MS
runagate|rundlet|rung/MS|runnable|runny/RT|runtish|rupiah/M|ruralism|rusher/M|russety|rusticate/GDS|rustiness/M|rusty/RPNT|ruth|ruths|rutting
rye/M|sabbath/M|sabin/S|saboteur/SM|sacaton|saccharoid|sacculate|sacellum|sachet/SM|sacker/M|sacral|sacraria|sacrifice/DRSMG|sacring|sacroiliac/MS|sacrum/M
saddest|saddlebag/MS|saddlery/S|sadiron|safelight|safflower/MS|saga/MS|sage/MYTRSP|saggy/RT|saguaro/MS|saiga/S|sailing/M|sain|sainthood/M|saith|salability/U
salacity/M|salami/SM|salep|salesgirl/SM|salesmen|saleswoman/M|salicylate/S|salient/SMY|salimeter|salivary|sallow/RYTP|salmagundi/S|salmonella/M|salmonoid|saloop|salsify/S
saltarello|saltbox/MS|saltigrade|saltire|saltus|salty/RZTP|salutarily|salver/M|samadhi|sambar/S|samekhs|samisen|samovar/SM|sampler/M|samurai/SM|sanbenito
sanctitude|sand/ZGMDRS|sandbag/SM|sandbank/MS|sandbox/MS|sandfly/S|sandiness/M|sandmen|sandstone/SM|sane/IYTR|sangria/M|sanguine/PY|sanitarily|sanitize/ZGDRS|sannyasi|sapajou
saphena|sapiens|sapless|saporific|sappanwood|sapphire/SM|sapping|sapsago/S|saran/M|sarcoma/MS|sarcous|sardonic|sargasso/S|sarky|sarong/SM|sartor/S
sash/MS|sass/GMDS|sassy/RPT|satanic|satanistic|sateen/M|sati|satiety/M|satiny|satirist/SM|saturable|saturnalia/S|satyagraha|sauce/MZGDRS|sauciness/M|sauerkraut/M
saurel/S|saury/S|sauteing|savagism|savate|saver/M|savor/MDRSG|savory/PTRSM|sawbones/M|sawfly/SM|sawyer/SM|saxophone/MS|saying/M|sc/C|scabbiness/M|scabies/M
scablike|scalar/S|scaleless|scalepan|scallop/GSMDR|scaly/RTP|scamming|scampi/M|scandalize/DRSG|scandic|scanner/SM|scant/CDSTG|scantling|scape/S|scaphoid|scapular/SM
scarceness/M|scarlatina/M|scarred/U|scat/MS|scatologic|scatter/ZGJSMDR|scatting|scavenger/M|scene/MS|scenting|scheduled/U|schemata|scherzando|schipperke/S|schist/M|schizoid/MS
schlepper|schlock/M|schmeer/S|schmuck/MS|schnook/MS|schnozzle/SM|scholastic|scholiast|schoolbook/SM|schooldays|schoolgirl/SM|schoolroom/SM|schooner/SM|sciatic|sciential|scientist/SM
scimitar/SM|sciolism|sciomancy|scirrhus|scissor/GDS|sclaff/SGD|sclerite/S|scleroma|sclerosed|sclerotomy/S|scofflaw/MS|scolex|sconce/SM|scoot/DRSZG|scorbutic|score/MZGDRS
scoreless|scorner/M|scorper|scotchs|scoundrel/MYS|scout/MDRSZG|scowl/MDRSG|scrabbler/M|scram/S|scrammed|scrapbook/SM|scrapheap/SM|scrappily|scrappy/TPR|scratchpad/S|screamer/M
screechy/TR|screening/M|screwball/MS|screwy/PRT|scrimp/SDRG|scrip/MS|scrofula/M|scrooge/MS|scrotal|scrounger/M|scrubber/SM|scrubwoman|scruffy/RPT|scrummage/GS|scruple/MGDS|scrutable/I
scrutinize/GDRS|scudded|scuffle/MGDRS|scullion/SM|sculpt/SGD|sculpture/DSMG|scumble/S|scup/S|scurfy/P|scut/S|scutch|scutiform|scutum|scyphozoan/S|sea/SM|seaborgium
seadog|seafood/M|seagull/MS|sealane|seam/GMDNS|seamark|seamy/RPT|seaquake/S|searcher/AM|seascape/SM|seasoned/U|seatbelt|seaward/MS|seaweed/MS|sebiferous|secco
seclude/GDS|secondment/S|secretin/S|sectarian/MS|section/AESM|sectoral|secularism/M|secure/DRSYTGL|sedan/MS|sedative/SM|sedgy|seduce/DRSZG|seductive/YP|sedulous/YP|seeded/U|seedless/P
seedy/RPT|seel/GDS|seemly/URTP|seer/M|seethe/DSG|segno/S|segueing|seigniory|seism/S|seismism|seizure/MS|selah|selected/UA|selector/MS|selenious|selfheal
sellotape/DSG|selvage/MDS|semantic/S|semantics/M|sematic|sememe|semiannual/Y|semibreve/S|semiliquid|seminal/Y|seminary/SM|semipro/S|semisolid|semivowel/SM|senary|send/ZGRS
sene|seneschal/S|senility/M|senna/M|senor/MS|sensate/NX|senseless/PY|sensible/P|sensualism/S|sent/FAU|sentiently|sentimo|sepaloid|separably/I|separatism/M|sepia/M
sepsis/M|septarium|septenary|septically|septicity|septime|septuor|sepulcher/GMDS|seqq|sequela|sequencing/M|sequin/SMD|seraglio/MS|seraphic|sere/TR|serenity/M
serge/M|serialist|seriate|series/M|serigraphs|seringa|serjeant/S|serotonin/S|serrate/XND|serrulate/N|service/EMS|servicemen|serviette/MS|servings|sesterce|set/AISM
setback/MS|setsquare/S|setter/M|settlement/AM|settlor|sevenfold|several/MY|severeness/M|sewan|sewing/M|sexism/M|sexpartite|sextan|sexy/PTR|sforzando/S|sgd
shabbily|shadbush/S|shaded/U|shading/M|shadowless|shaft/MDSG|shagginess/M|shah/M|shakeable|shaker/M|shako/S|shaley|shallot/MS|shalt|shamanism/S|shamble/JMGDS
shamefaced/YP|shameless/YP|shamming|shamus|shanghai/DSG|shanty/SM|shapeless/YP|shard/MS|sharia/M|sharp/MDNRYSPXZTG|sharpie/MS|shattering/Y|shaveling|shaw|shear/MDRSJZG|sheath/JM
sheaths|shed/MS|sheeny/TR|sheepfold/SM|sheepshank/S|sheepwalk/S|sheet/MDSG|sheikh/M|shelduck/S|shellacked|shelled/U|shelty|shend|sheqel|sherry/SM|shewn
shiftily|shifty/RPT|shiksa/S|shilling/M|shimmering/Y|shin/ZGMDRS|shine/MS|shinguard/M|shinned|shiny/TRP|shipborne|shipfitter|shipmate/SM|shippable|shipping/M|shipwreck/GMDS
shirk/ZGDRS|shirt/GMDS|shirtmaker/S|shirty/RT|shitload/!|shitwork|shivahs|shivery|shmooze/DSG|shoat/MS|shocker/M|shockwave|shoddy/PRMT|shoebox|shoeless|shoestring/SM
shogun/MS|shook|shooting/M|shopfitter/S|shopkeeper/MS|shoptalk/M|shore/MGDS|shoreward|shortbread/M|shortcrust|shortfall/MS|shortlist/DGS|shortstop/MS|shote|shotten|shove/MGDRS
shovelhead/S|showboat/MDGS|shower/MDG|showground/S|shown|showroom/MS|showy/TRP|shrapnel/M|shredder/MS|shrewdness/M|shrewmouse|shrieve|shrillness/M|shrink/MRSBG|shrivel/SGD|shrub/MS
shrugged|shtick/MS|shuddering/Y|shul|shunt/MSDG|shuteye/M|shutterbug/MS|shy/TGDRSMY|shyness/M|sialoid|sibilancy|sibship|siccative|sickbay/S|sickie/MS|sickly/RTP
sickroom/MS|sidearm/SM|sideburns/M|sideline/DSMG|sidemen|siderolite|sidesaddle/MS|sidesmen|sidewalk/MS|sidewheel|siege/MS|sierran|sifted/U|sighs|sightless/PY|sigma/MS
sign/AFCGDS|signatory/SM|signer/CMS|significs|signor/FMS|signorina/MS|signpost/GSMD|sild/S|silent/MRYST|silica/M|silicify|silicone/M|silique/S|silkiness/M|silky/TRP|silly/TRSMP
siltation|silva/S|silverware/M|simar|simile/MS|simoniac|simoom/S|simpering/Y|simpleton/SM|simulate/EDSGNV|simulcast/GMDS|sin/ASM|sincerity/IM|sinecurism|sinfonia|sing/BZGMDRYS
singer/M|singles/M|singletree/SM|singular/SMYP|singultus|sinistral/Y|sinkage|sinned|sinter/GDS|sinusoidal/Y|sipping|siren/M|sirloin/SM|sirree/M|sissified|sisterhood/MS
sitar/SM|sitemap/SM|situ/S|six/MSH|sixshooter/M|sixteenths|sixtieths|sizar|sizing/M|ska/M|skate/MZGDRS|skater/M|skedaddle/MGDS|skeletal|skep/S|skepticism/M
sketchbook/S|sketchpad/S|skewbald/S|skiable|skibob/S|skidpan/S|skiff/SM|skillful/UY|skimmer/SM|skimpily|skincare/M|skink/S|skinniness/M|skintight|skipped|skirl/SDG
skirt/SMDG|skittish/YP|skivvy/DSMG|skosh|skulker/M|sky/GSM|skydiving/M|skyjacking/M|skyrocket/GSMD|skysweeper|skywriter/SM|slabber/DSG|slacker/M|slagged|slain|slammed
slanderer/M|slangy/RTP|slap/MS|slapped|slash/MDRSZGJ|slather/SDG|slaty/RT|slave/DRSMZG|slavey/S|slaw/M|sld|sleazeball/S|sled/MS|sledge/DSMG|sleekness/M|sleepiness/M
sleepwalk/ZGSDR|sleepy/RPT|sleeve/DSM|sleight/SM|slept|slew/MDGS|slicer/M|slickness/M|slideshow/MS|slim/YPS|slimmed|slimmish|sling/SMRZG|slinkily|slipcover/MS|slippage/MS
slipsheet|slipup/S|slithery|slivovitz/S|slobbery|slogan/SM|sloop/SM|sloppily|slops/M|slot/MS|sloths|slouch/ZGMDRS|sloughs|slovenly/PTR|slowish|slub/S
sluff|sluggardly/P|sluggish/PY|slum/MS|slumdog/SM|slummer|slung/U|slurred|slushily|sluttish|slype|smallage|smallish|smalltalk|smalto|smarm/S
smart/SMDNRYXTGP|smarts/M|smash/MDRSZG|smattering/M|smeary/RT|smelliness/M|smeltery/S|smilax/M|smirch/GMDS|smirky|smithery|smitten|smoggy/RT|smoking/M|smoldering/Y|smoodge
smoothie/MS|smote|smudgy/TR|smuggle/ZGDRS|smurf/S|smuttiness/M|snafu/SM|snake/DSMG|snakemouth|snaky/RT|snapdragon/SM|snappiness/M|snappy/TRP|snark/S|snarler|snatcher/M
snazzy/TRP|sneakily|sneck|snick/SDRZG|snidey|sniffy/RT|sniggle|snippy/RTP|snivel/SMDRZG|snobbery/M|snog/S|snook/S|snootful|snooze/DRSMG|snorkeler/M|snot/MS
snout/SM|snowbelt|snowblower/MS|snowbound|snowfall/SM|snowline|snowplow/SGMD|snowslide|snub/MS|snuffbox/MS|snug/MYSP|snuggest|so|soap/MDGS|soapily|soapwort/S
soave|sobbing/YS|sobriety/IM|soccer/M|sociably/U|sociology/M|sociometry/S|sociopathy|sockeye/SM|soda/MS|sodded|sodomite/MS|sofa/MS|softa|softcover|softy/SM
soigne|soiled/U|sojourner/M|sola|solander|solaria|solatium|soldier/MDYJSG|sole/FSDGM|solemn/PTRY|solenoidal|solicit/GDS|solicitous/PY|solidago|solidus/M|solipsist/S
solitarily|solleret/S|solon/S|solubilize/I|solubly/I|solutes|solved/U|somatic|somberness/M|somebody/SM|someplace|somewhat/S|sommelier/S|somnolent/Y|sonar/SM|sone/S
songfest/SM|songwriter/SM|soniferous|sonobuoy|sonority/SM|soon/RT|soother/M|soothsayer/M|sop/SM|sophistic|soporific/MS|sopping|sora|sorbose|sordid/PY|sordino
soreness/M|soricine|sororate|sorption/CA|sorriness/M|sorry/RTP|sorted/U|sortilege|sot/SM|sottish/Y|soubrette/S|sought/U|soundalike/S|soundcheck/S|soundness/UM|soundstage
soupspoon/S|source/ADSMG|sourish|sourwood/S|soutane/S|southbound|southwest/ZMR|souvenir/SM|sovietism/S|sower/M|soymilk/S|space/DRSMZGJ|spaceless|spacer/M|spacewalk/SGMDR|spacial
spacing/M|spadefish|spadices|spaghetti/M|spall|spammed|span/IS|spang/SDYG|spank/SMDRZGJ|spanning/I|sparerib/S|sparing/UPY|sparkling/Y|sparred|sparsity/M|spasmodic
spasticity/S|spathic|spatted|spatula/SM|speak/SRZGBJ|spearhead/GMDS|spec/MS|specialty/SM|speciesism|specific/MS|specified/U|specious/YP|specs/M|spectate/DSG|spectra|specular
speculator/MS|speechify/DSG|speedboat/SM|speeding/M|speedway/SM|spelean|spell/BJSMDRZG|spellcheck/MDRZGS|spelling/M|spence/R|spermaceti/S|spermatium|spermic|spermous|spewer/M|sphene
sphere/SM|spheroid/SM|spherulite|sphygmic|spic/S|spice/DRSMG|spiciness/M|spiculum|spiderwort/S|spiff/SDG|spike/DSMG|spiky/RPT|spillover/SM|spinal/SMY|spindrift/S|spinescent
spinless|spinney/S|spinous|spiral/SGMDY|spirea/SM|spirillum|spiritism|spirketing|spirula/S|spitball/SM|spitter|spittoon/MS|splashily|splatted|splay/SMDG|spleenful
splendid/RYT|splendrous|splenic|splice/DRSMZG|splint/SZGMDR|splitter/S|splosh/DSG|splutter/GMDS|spoilage/M|spoilsman|spokeshave/S|spoliation/CM|spongin|sponson|spook/SMDG|spool/SMDRG
spoonerism/MS|spoony|sporangia|sporocyst|sporogony|sporozoite/S|sportiness/M|sportscast/MRZGS|sportswear/M|spot/CMS|spotlit|spottiness/M|spouse/SM|sprag/S|sprawl/GSMD|spread/ZGBSMR
sprigged|springhead|springlet|springwood|sprinkling/M|sprite/SM|sprocket/MS|spruceness/M|spry/RYT|spume/DSMG|spumy|spur/MS|spurn/SDRG|spurt/SMDG|sputter/MDRGS|spyhole
sqq|squad/SM|squama|squamose|square/PDRSMYTG|squash/GMDS|squatted|squaw/SM|squeaker/M|squeal/SZGMDR|squeegee/MDS|squeezer/M|squib/SM|squiffy/RT|squill/S|squire/DSMG
squireship|squirt/SGMD|sriracha|st/R|stabbing/MS|stabilize/CDSG|stableman/M|stably/U|stackup|stadium/MS|staffer/MS|stag/MDGSJ|stagecraft/M|staghound/S|stagnancy/M|stagy/PRT
stained/U|stairhead/S|stalag|stalemate/DSMG|stalking/M|stamen/SM|staminody|stammering/Y|stance/ISM|standalone|standby/M|standfast|standstill/MS|stank|stannum|stapes/S
staple/DRSMZG|starburst/S|starchy/PTR|starer/M|stargaze/DRSZG|starless|starling/SM|starry/TR|startle/GDS|starve/DSJG|stash/MDSG|statant|stated/U|statesman/M|static/SM|stationary
statism|stator/S|statuette/MS|staysail/S|steadfast/YP|steady/TGPDRSM|stealage|stealthy/TPR|steampunk|steamtight|stearin/S|stedfast|steeliness/M|steelworks/M|steep/SMDNRYPXTG|steerage/M
steersmen|stegosauri|stela/S|stellate/D|stemless|stemmed|stemwinder|stenograph/ZR|stenos/GDS|stenotypy|step/IMS|stepdad/MS|stepparent/SM|stepsister/MS|stereo/SM|sterigma
sterling/M|sternness/M|steroidal|stet/S|stetting|stewardess/MS|stge|stich|sticker/M|sticktight/S|stickybeak|stiffening/M|stifling/Y|stigmatic|stilly/RT|stimulate/DSGNV
stingaree|stingo|stinkbug/SM|stinkpot/S|stinky/RT|stipend/SM|stippling/M|stipule|stirps|stirrup/SM|stitchery/M|stoa|stocking/SMD|stockman|stockroom/MS|stodge/S
stogie/MS|stokehole/S|stolid/RYTP|stoma/S|stomachic|stomatic|stomp/GSMD|stonemason/MS|stoniness/M|stood|stoop/GSMD|stope|stopover/MS|stopper/GSMD|stor|store/ADSG
storeroom/SM|stormily|stormy/RPT|storyline|stotinka|stout/TSMRYP|stove/RSMZ|stowaway/MS|strabismus/S|straggle/DRSZG|strait/MNYSXP|strake/S|strangler/M|strappado|strata|strategics/M
strathspey|stratiform|strawberry/SM|stray/GSMD|stream/MDRJSZG|streamline/DRSZG|streetcar/MS|streetwise|strengths|strepitous|stressed/U|stretto|stria/M|strick/N|strictness/M|stridence/S
stridulant|strife/M|striker/M|stringent/Y|striped/U|stripper/MS|stripy|strobila|stroke/MGDS|strong/RYT|strongman/M|strontian|stropped|stroud|struck|strudel/SM
strummed|strut/SM|strutting/Y|stub/MS|stubble/M|stubby/PRT|stuck/U|studding/M|studhorse/S|studio/MS|stuffiness/M|stumbling/Y|stumpy/TR|stunned|stunt/GSMD|stupe
stupefying/Y|stupor/MS|sturdy/TRP|stuttering/Y|stylet/S|stylite/S|stylograph|stypsis/S|styrene/S|suasive/E|sub/SM|subadar|subaltern/MS|subaqua|subarea/MS|subaverage
subbed|subchaser|subclauses|subcompact/SM|subcranial|subdivide/GDRS|subdual|subdued/U|subentry|subfield|subgenera|subgroup/MS|subhuman/MS|subjacent|subjective/PY|subkingdom/S
sublethal/Y|sublingual|sublunary|submersion/M|subminimal|submission/AS|submitting/A|suboptimal|suboxide|subpart|subplot/MS|subregion|subsample|subscript/MS|subsellium|subseries
subsidence/M|subsidy/SM|subsocial|subspace/S|substitute/BXMGNVDS|subteen/SM|subtend/SDG|subtile|subtlety/SM|subtorrid|subtrahend/SM|subunit/S|subvariety|subvert/SDRZG|subzero|success/VMS
successive/Y|succor/SGMD|succubi|succulent/SMY|succussion/S|sucker/GMD|sucrase|suctional|sudatorium|suddenness/M|suds/M|suet/M|sufferably/I|suffice/DSG|sugarcane/M|sugarplum/MS
suicidal/Y|suitably/U|suiting/M|sulcate|sulfide/SM|sulfurous|sulky/TRSMP|sullied/U|sulphuryl|sultrily|sumac/M|summand|summary/PSM|summed|summertime/M|summing
summoner/M|sumpter/S|sumptuous/PY|sunbath/ZGMDRS|sunbaths|sunblock/MS|sunburn/SGMD|sundeck/S|sundial/SM|sundries/M|sunflower/MS|sunhat/S|sunlight/M|sunniness/M|sunroof/SM|sunshade/MS
sunstone/S|suntanned|sunward|superable/I|superaltar|superb/RYT|supercity/SM|superdense|superfine|supergiant/S|superheavy|superliner|supermom/MS|superorder/S|superpower/SM|supersize/GDS
superstore/MS|superuser/S|supervise/XGNDS|supinator|suppertime|supplejack/S|suppliance|support/MDRSBJZGV|supporter/M|supposed/Y|suppressor/SM|supt|surbase/DS|surculose|surefooted|suretyship
surfaced/U|surfboat/S|surfing/M|surgeon/MS|surgy|surliness/M|surplus/MS|surprint/S|surprising/UY|surrealism/M|surreality|surrender/MDSG|surrogacy/M|surv|surveyor/SM|survive/DSGB
suspect/SMDG|suspense/XMNV|suspensor/S|sustain/SDRBLG|sustained/Y|susurrus|suture/MGDS|swab/MS|swacked|swagged|swagsman|swampland/MS|swank/TGSMDR|swanned|swap/MS|swaraj
swarth|swash/GMDS|swat/MS|swaths|sway/MDGS|swearer/M|sweatbox/S|sweats/M|sweaty/RTP|sweepback|sweetcorn|sweetheart/SM|sweetness/M|swellfish|sweltering/Y|swerve/MGDS
swiftness/M|swill/GSMD|swimsuit/SM|swine/SM|swingeing|swinish|swirl/GSMD|switch/MDRSZGB|switcher/M|switchmen|swiz|swoon/SGMD|swordbill|swordsman/M|swore|swotting
sybarite/SM|sycamore/MS|sycophancy/M|sycosis|syllabify/DSNG|syllable/ES|syllepses|sylphic|sylvan|sym|symbiotic|symbolical/Y|symbolize/DSG|symphonic|symphonize|symploce/S
symptom/MS|synapse/MS|syncarpous|synclastic|syncopator|syncretist|syncytium/S|syndrome/SM|synectics|synergic|syngamy|synodical/Y|synonymize|synopses|synoptical/Y|syntheses
synthetic/SM|sypher|syringa/S|syrup/SM|syst|systemize/GDS|syzygy/S|tab/SM|tabbed|tabernacle/DSM|tablature/S|tablecloth/M|tabloid/SM|tabouleh|tabulation/M|tach/S
tachograph|tachyon/S|taciturn/Y|tacket|tackler/M|taco/MS|tactile/Y|tael|tafia|tagging|tagmemic/S|taiga/MS|tailboard/S|tailgater/M|taillight/MS|tailpiece/S
tailspin/SM|taint/MDSG|taka/S|takeoff/MS|takin/S|talapoin/S|tale/MNRS|talented/U|taligrade|talismanic|talky|tallier/M|tallness/M|tallyho/MDGS|taluk|tamandua/S
tamarin/S|tambac/S|tambourine/MS|tameless|tammy/S|tamperer/M|tanager/MS|tang/MS|tangential/Y|tangle/UDSG|tangy/RPT|tankage/S|tannage|tannery/SM|tanning/M|tantalite/S
tantara|tantric|tape/MS|tapestry/SM|taphouse/S|tapped/U|taproom/SM|taradiddle/S|tarantula/SM|tardigrade/S|tare/MS|tarlatan|tarmacking|tarnished/U|tarpan/S|tarring
tarsia/I|tartan/MS|tartlet/S|tarty/T|task/GMDS|tassel/MDSG|tasteful/EPY|taster/M|tasty/TRP|tatouay/S|tattersail|tattler/M|tattooist/SM|taunt/ZGMDRS|taurine|taut/PXTNRY
tautologic|taw/S|tawniness/S|taxaceous|taxer/M|taxidermy/M|taxiway/S|taxonomic|taxonomy/SM|tazza|teabag/S|teach/UAGS|teaching/SM|teahouse/S|teal/MS|teammate/MS
tear/BGMDRS|teargas/MS|tearjerker/MS|tease/JMZGDRS|teasing/Y|teatime/S|technic/S|tectonic/S|ted/S|teem/GDS|teenager/M|teetotaler/M|tegmen|tel/SY|telecaster/M|telega
telegraph/MDRZG|telegraphy/M|telemetric|telepathic|telephone/DRSMZG|teleport|telescopic|televise/XGNDS|teleworker/S|telic|tell/AGS|tellurate|tellurion|telly/SM|telpherage/S|temp/MDRZTGS
tempest/SM|template/S|temporize/FGDS|tempted/U|tempura/M|tenably|tenacity/M|tenant/SMDGB|tench/S|tendency/SM|tenderfoot/MS|tenderizer/M|tendinous|tenebrous|tenfold|teniafuge
tenno/S|tenpins/M|tense/IRYTNVXP|tensility|tensional/I|tent/DGSM|tentation|tenterhook/MS|tenuis|tenure/DSMG|tepee/SM|tepid/YP|terabit/SM|terajoule/S|teratology/S|terce/S
tercet/S|teredo/S|terf|tergum|terminable/IC|termite/SM|ternary/SM|terpineol|terrace/DSMG|terrane|terrazzo/MS|terrible/P|terrier/M|terrifying/Y|terror/SM|terse/RYTP
tertiary/S|tesselate/N|tesserae|test/AKFCDGS|testaceous|testator/MS|testcard|testes|testify/ZGDRS|testiness/M|tetanal|tetany|teth|teths|tetrameter/SM|tetrapody
tetrastich|tetter|textile/MS|textualist/F|thalassic|thallic|thalweg/S|thank/SDG|thatching/M|thaw/MDGS|thearchy|theatrics/M|thecae|theine|theistic|thenar
theocratic|theogony|theomachy|theophany|theorist/SM|theosophic|therap|there/M|thereby|therein|thereof|thereunder|thermal/MYS|thermic|thermos/MS|theropod/S
these/S|thetic|theurgy/S|they|thick/PMNRYXT|thicket/MS|thickleaf|thief/M|thievish/P|thimbleful/SM|thin/YSP|thingy/S|thinnest|thionate|thiourea|thirstily
thirteenth/M|thirty/HSM|thistly|tho|thong/SM|thorite/S|thorniness/M|thou/MS|thralldom/M|threadbare|thready/TR|three/SM|threescore/MS|threnodial|threonine/S|threw
thriller/M|thrive/DRSG|throaty/RTP|throe/SM|thrombosis/M|throne/CDS|throttler/M|throw/SMRZG|thrown|thrummed|thruway/MS|thug/MS|thuja|thumbprint/SM|thump/SMDG|thundery
thus/Y|thwart/GSMD|thymosin|thyroid/MS|thyself|tibiae|tical/S|ticking/M|tidal/Y|tiddlywink/S|tideless|tideway/MS|tidy/DRSMTGP|tiebreak/RSZ|tier/MD|tiffin/S
tighten/ZGDR|tightwad/MS|til/H|tile/MZGJDRS|tiling/M|tillage/M|tilt/MDRGS|timbale/S|timberline/MS|time/MYZGJDRS|timeless/PY|timely/UPRT|timework/S|timidity/M|timocratic|timpani/M
tincal|tinder/M|tineid/S|tinged/U|tinhorn|tinkle/DSMG|tinnily|tinny/PRT|tinsmith/M|tinware/M|tipcat|tippex/GDS|tipsily|tipsy/RPT|tirade/SM|tired/PRYT
tiresome/PY|tissue/SM|titania/S|titanium/M|titfer|titian/M|titivate/DSGN|title/ADG|titlist/MS|titrate/XGNDS|titty/S|tizzy/SM|tnpk|toadfish|toadyism/M|toboggan/ZGSMDR
toccata/S|tod|toddy/SM|toecap/SM|toenail/MS|toft|together/P|togging|toil/MDRZGS|toiletry/SM|toilworn|tokenism/M|tolar|told/AU|tolerably/I|tolerate/GNDS
tollbooth/M|tollway/SM|toluene/M|tom/SM|tomb/MDGS|tomboy/MS|tome/MS|tomogram|tomography/M|ton/SM|tone/IZGDRS|toner/IM|tongue/MGDS|tonicity/S|tonneau|tonsorial
tony/RT|tool/ADGS|toolmaker/MS|tooth/MD|toothless|toothsome/PY|tootle/GDS|topaz/MS|tope/S|topgallant/S|topiarist|topicality/M|topmast/SM|topog|topography/SM|toponym/S
topped|topsail/SM|toque/SM|torchwood|toreutic/S|tormentil|tornado/M|torose|torpid/Y|torque/MGDS|torrent/SM|torridness/M|torsional/Y|tortfeasor|tortious|tortricid/S
torture/DRSMZG|tosh/S|tot/SGMDR|totality/SM|totaquine|totemism/S|tottery|touchback/S|touchhole|touchline/S|touchwood/S|toughener/M|toupee/MS|tourer/S|touristy|tourney/MS
touzle|towards|toweling/M|towhead/MDS|townee/S|townsfolk/M|towpaths|toxemic|toxicity/SM|toxoid|toyboy/S|trabecula|tracery/SM|tracheid/S|trachoma/S|track/ZGSMDRBJ
trackless|traction/FEACKM|trade/BJDRSMZG|tradesfolk|trafficked|tragic|train/EACGSD|trained/U|trainings|traitor/SM|trajectory/SM|trammed|tramontane/S|trampler/M|tramway/S|trans/I
transactor/MS|transaxle|transept/MS|transfer/MBS|transience/M|transition/GSMD|transitory/P|translate/ADSGV|translator/SM|translucid|transmit/AS|transp|transport/BSZGMDR|transposal|transverse/MYS|trap/MS
trapeze/SM|trapped|traprock|trashiness/M|trauma/MS|traumatize/GDS|traveled/U|traversal/SM|travesty/GDSM|treacly|treadmill/MS|treasure/BDRSMZG|treat/AGSMD|treatise/SM|trebly|tree/MDS
treelike|treenware|trehalose|trekker/SM|trematode/MS|tremendous/Y|tremor/MS|trenail/S|trenchant/Y|trend/GSMD|trepanned|trespasser/M|triable|triadic|trialing|triatomic
tribadism|tribe/SM|tribrach|tribunary|trice/M|trichiasis|trichome|trichosis|trickily|trickster/SM|triclinium|tricrotic|tricyclic/S|triecious|trier/SM|triffid/S
trifling/Y|trifolium|trifurcate|trigonal|trigonous|trihedron|trilateral/S|trilinear|trillion/SMH|trilobate|trimaran/MS|trimmest|trinary|trinket/SM|triode/S|trip/MYS
tripe/M|triphammer/S|tripinnate|tripletail/S|triploid|tripody|tripper/SM|triptych/M|trireme/SM|trisector|trismus|tristich|trite/FPYT|tritium/M|triumph/GMD|triumphant/Y
trivalency|trivial/Y|trivium/M|trochaic|trochee/SM|troll/SZGMDR|tromp/SGD|troop/SZGMDR|trope/SM|tropical/Y|tropism/SM|trotting|troubled/U|trounce/DRSZG|trouser/SM|trout/SM
trow/DSG|truant/GMDS|trucker/M|truculence/M|true/MTGPDRS|truffle/MS|trull|trumpet/ZGMDRS|truncation/M|trunk/SGM|truss/GMDS|trustily|truth/ZMR|truthiness|trying/Y|trysail
tsarevna|tsunami/SM|tuba/MS|tubby/TRP|tubercle/SM|tuberosity/S|tubular|tubulure|tucket|tufter/M|tugboat/MS|tugrik/S|tuitionary|tulle/M|tumbledown|tumbrel/SM
tumid/Y|tumorous|tumult/SM|tun/SZGMDRBJ|tune/MS|tuneless/PY|tungstate/S|tunic/SM|tunnel/JSMDRZG|tuple/S|turaco/S|turbid/YP|turbinal/S|turbo/SM|turbojet/SM|turbulence/M
turducken/SM|turfy|turgid/PY|turgor/S|turn/AMDRSZG|turncoat/SM|turnery/S|turnoff/MS|turnpike/MS|turnstone/S|turpitude/M|turtle/SM|tusche|tussah|tussock/MS|tutelage/M
tutored/U|tutti/SM|tux/MS|twaddler/M|twas|tweak/SMDG|tweediness/S|tweeny|tweeze/DSZG|twelve/SM|twerk/SDG|twiddle/MGDRS|twigging|twill/MD|twine/UDSG|twink/SY
twinning|twirly|twisty/TR|twitted|twixt|twohanded|twp|tyg|tymbal|tympanist/MS|tympany|type/AGDS|typeface/MS|typhoon/MS|typicality/M|typing/M
typologist|tyrannical/Y|tyrant/SM|tyrosine/S|ubiety/S|udometer|uglify/GNDS|uhf|ukase/SM|ulceration/M|ulmaceous|ultima|ultimo|ultraism|ultrapure|ultrasonic/S
ultravirus|um|umber/M|umbilicus/M|umbrageous|umiak/SM|umpteen/H|unanimous/PY|unapt|unassuming/YP|unbend/SG|unblock/DSG|unbox/GDS|unbuild|uncaring|unchurch/D
uncinate|uncle/SM|unclench/D|uncomic|unconcern/M|uncourtly|uncrowded|unction/IS|uncut|undecided/SM|underbelly/SM|underbite|underbrush/M|underclass/MS|underdress/GDS|underfloor
underfur/M|undergo/G|underhand|underlay/SMR|underlinen|underneath/M|underpaid|underpass/MS|underpin/S|underplot|underprop|underscore/DSMG|undershot|undersold|understand/SGBJR|understate/DSLG
understory|understudy/GDSM|undertaker/M|undertow/SM|underusing|undervest|underwear/M|underwing/S|underwrite/ZGRS|undine/S|undoubted/Y|undulant|undutiful|unease/M|unemployed/M|unequal/DY
uneven/Y|unexciting|unexplicit|unfair/PTRY|unfelt|unfitting/Y|ungainly/PT|ungodly/T|unground/D|unguent/SM|ungula|unhandsome|unhygienic|unicorn/SM|unideaed|unific
uniflorous|unilobed|unionist/MS|unipod|uniseptate|unitarily|unities|univalent|unjam|unkind/T|unknowable/M|unlay|unlikeable|unliterary|unlovely/TR|unmannerly
unmeet|unmissable|unmown|unnerving/Y|unoriginal|unpeople/D|unpile|unpoetic|unprepared/Y|unravel/GDS|unreal|unrelieved/Y|unriddle|unroll/GDS|unruliness/M|unsaturate/D
unseeing/Y|unsettling/Y|unshapen|unshroud|unsling|unspecific|unsporting|unstamped|unsterile|unstopping|unsubtle|untempting|unthread|until|untruth/M|unwary/T
unwell|unwisdom|unwomanly|unworkably|unwrapping|upbear|upbuild|upcountry/M|upend/SGD|upgrowth|uphill/MS|upland/MS|upmost|uppercase/M|upping|upraise/DSG
uproar/SM|uprush|upshot/SM|upstage/GDS|upstate/M|upsurge/MGDS|upswing/MS|upthrow/S|uptown/M|upwell/G|uralite|uranium/M|uranology|urban|urbanite|urea/M
ureide|urethane/M|urge/MGDRSJ|uric|urinary|urogenital|urological|uropygium/S|urtexte|urus/S|usably/U|used/U|usherette/SM|usual/PMY|usurious/PY|usury/M
uterine|utilize/GBDRS|utopianism|utterance/SM|uvea/S|uvulitis/S|vacant/Y|vaccinator|vacuolar|vacuum/GSMD|vagal|vagina/SM|vagrancy/M|vagueness/M|val|valentine/SM
valet/SMDG|valgus|valid/Y|validity/IM|vallation|valor/M|valse/S|valuation/CAMS|valued/U|valvate|valvule|vamp/AMDGS|vampish/Y|vanadinite/S|vandal/SM|vang
vanilla/SM|vanishing/Y|vanquish/ZGDRS|vanward|vapidness/M|vaporific|vaporize/DRSZG|vapory|vargueno|varicocele|varicotomy|varietal/SMY|variole|variometer/S|varistor|varletry
varsity/SM|varying/U|vasomotor|vast/MRYTSP|vat/SM|vaticinate/NX|vatting|vault/SMDRZG|vaunt/SMDRZG|veal/M|vedalia/S|veep/MS|vegan/SM|vegetable/SM|vegetate/GNVDS|vegged
vegging|vehicle/MS|vein/MDGS|veiny|velar/SM|veld/MS|vellicate/GDS|velocity/SM|velure|velvety|venality/M|vend/DGS|vendible|venenose|venerably|venereal/Y
venge|venial/Y|venire|venom/M|venous/Y|ventail/S|ventral/Y|ventriculi|venule/S|verapamil|verbal/MYS|verbality|verbena/SM|verbify/GDS|verdancy/S|verdigris/GMDS
verdurous|vergeboard|verified/U|veristic|verjuice|vermicular|vermifuge/S|verminous|vernalize|veronica/M|versa|versed/U|versioned|versus|vertebral|verve/M
vesicae|vesicatory/S|vesper/MS|vespiary|vestiary|vestigial/Y|vestryman/M|veteran/SM|veto/MDG|vex/GDS|vi|viably|viatica|vibes/M|vibrant/Y|vibratile
vibrator/SM|vibrissae|vicarial|vicarship/S|vicegerent/SM|vicereine/S|vicing|victimize/GDRS|victorious/YP|vicuna/MS|videophone/MS|vidicon|viewership/M|viewpoint/MS|vigilance/M|vigor/M
viii|vile/YTPR|vilipend|villain/SM|villeinage/M|villose|vim/MN|vindaloos|vindicator/MS|vine/MS|vinic|viniferous|vinous/Y|vinylidene|violaceous|violence/M
viperine|viragoes|virescence|virgin/MS|virgulate|viridian|virility/M|virtu/S|virtue/SM|virtuoso/M|virulent/Y|viscacha/S|viscidity/S|viscosity/M|viscounty/S|vise/ACMGDS
vision/KGDSM|visit/ASGD|vista/SM|visualizer/M|vital/SY|vitality/M|vitals/M|vitelline|vitiator|vitiligo/S|vitrescent|vitriol/M|vitta|vituperate/GNVDS|viva/MS|vivacity/M
vividness/M|viviparity|vixenish/Y|vizier/SM|vlf|vocable/MS|vocalism|vocation/FIKASM|vodka/SM|voice/IMGSD|void/MDRSGB|voiture|volatile/S|volcanic|volcanoes|volitant
volley/GSMDR|volt/AMS|voltameter|voluble/P|volumetric|voluptuous/PY|voluted/I|volvulus/F|vomitous|voracious/PY|vortical/Y|vorticular|vote/CGVDS|voucher/M|vow/SGMDR|voyager/M
vulcanite/S|vulgarian/MS|vulgarize/ZGDRS|vulnerary|vulturous|vulvar|vying|wacke|wacky/RPT|waddle/DRSMG|wadge/S|waffle/MZGDRS|wafture/S|wager/ZGMDR|waggery/SM|waggle/MGDS
wagoner/M|wahoo/S|wailer/M|wainscot/SJMDG|waistband/MS|waistline/MS|waitperson/MS|waive/DRSZG|waldgrave|walk/BMDRZGS|walkies|walkover/MS|wallaby/SM|wallboard/M|wallflower/MS|wallpaper/SMDG
waltz/ZGMDRS|wampum/M|wander/DRSJZG|wanderlust/SM|wangler/M|wannabe/SM|wannest|wanted/U|wapiti/MS|warbonnet/SM|wardmote|wardship|warfarin/S|wariness/UM|warlock/MS|warmed/U
warmish|warmth/M|warp/MDRGS|warpaths|warranty/DSMG|warring|wart/MS|wary/UPRT|washable/SM|washcloth/M|washer/M|washin|washroom/MS|washwomen|waspish/YP|wastage/M
wastewater|watchable/U|watched/U|watchmaker/MS|watchstrap/S|waterage|waterfall/SM|wateriness/M|waterline/MS|waterman|watermill/MS|waterscape|watertight|watery/PTR|wattmeter|wavefront
wavelet/SM|waver/ZGMDR|waviness/M|waxbill|waxwork/SM|wayfarer/MS|waylayer/M|wayside/SM|wayzgoose|weak/PNRYXT|weakish|weald/S|wean/DRGS|weaponeer|wear/MRBJSZG|weariful
wearisome/YP|weasand|weave/IUASG|webby/TR|webfoot/M|webmaster/SM|webworm/S|wedding/SM|wee/RSMT|weedless|weekday/SM|ween/DSG|weep/MRJSZG|weever|weigela/S|weighed/U
weightily|weird/PTRY|weka/S|welfare/M|wellborn|wellness/M|welsher/M|wen/M|went|wernerite|west/MRZG|western/SZMR|westernize/GDS|wetback/SM|wetsuit/S|wetting
whale/DRSMZG|whaler/M|whamming|whapped|wharfinger|wheal/SM|wheatmeal|wheedler/M|wheelbase/SM|wheelie/SM|wheelwork/S|wheezily|whelm/SDG|whence|whensoever|wherefore/MS
whereof|whereunto|whether|whetting|which|whidah|whiffle/R|whilst|whimsical/Y|whinchat/S|whingeing/Y|whiny/RT|whipped|whipping/SM|whipstall|whir/MYS
whirlpool/MS|whirring|whisker/MD|whisper/JMDRSZG|whistle/MZGDRS|whitebait/S|whitefish/MS|whiten/ZGDRJ|whiteout/SM|whitetail/MS|whitewash/MDRSG|whitey/SM|whiting/M|whittle/ZGDRS|whizkid/M|whizzing
whoever|wholesale/MZGDRS|whomp/SDG|whooper/M|whopped|whoredom/S|whoreson|whose|whosoever|whupping|whydahs|wickedness/M|widener/M|widget/S|width/M|wielder/M
wife/MY|wigeon/M|wiggler/M|wigwag/SM|wiki/MS|wildcat/MS|wildebeest/MS|wildfowl/M|wilds/M|wiliness/M|willful/PY|willowy|wily/RTP|wimple/DSMG|winch/MDSG|windbag/SM
winded|windgall|windiness/M|windless|windowless|windpipe/MS|windscreen/SM|windsurf/ZGDRS|windtight|wine/MS|winemaker/MS|wineskin/S|wingless|wingover|wink/MDRSZG|winnable/U
winnower/M|winter/GSMD|winterize/GDS|wintry/TRP|wiper/M|wiredraw|wirer|wiring/M|wise/MYTGDRS|wisher/M|wisp/MS|wistful/YP|witchcraft/M|witchy|withal|withdrew
witherite|withhold/SG|without|withy/S|witness/MDSG|witter/SGD|witting/UY|wivern/S|wizen/D|woad/MD|wobbliness/M|woebegone|woefulness/M|wold/MS|wolfish/Y|woman/M
womanizer/M|womanly/RPT|women/M|womera|wonder/MDGLS|wonderland/MS|wonk/MS|wood/MDNSG|woodcarver/MS|woodcock/SM|woodenware|woodlot/SM|woodnote|woodruff/S|woodsiness/M|woodwaxen/S
woof/MDRSZG|woolfell|wooliness|woolsack|woozily|wordily|wordplay/M|wore|workable/P|workbag/S|workday/SM|workforce/SM|workingman/M|workpeople|works/M|worksite/S
worktop/S|world/SM|worldly/UTP|wormhole/MS|worn/U|worrisome|worse/RM|worshipful/Y|worth/M|worthless/PY|worthy/UPRT|would/S|woundwort|wows/R|wraithlike|wrapper/SM
wrath/M|wreathe|wrecker/M|wrench/MDSG|wrestling/M|wriggle/MZGDRS|wring/SZGMR|wrinkly/TRSM|wristwatch/MS|writer/M|writing/M|wrongdoing/SM|wrought/IA|wryest|wulfenite|wussy/RSMT
xanthein|xanthine|xanthous|xcix|xenia|xenophobe/MS|xeric|xerography/M|xerophyte/S|xerox/MDSG|xor|xv|xx|xxiv|xxvii|xxxii
xxxv|xylem/M|xylography|xylophone/SM|xyster|yabber|yachtsmen|yahoo/SM|yakking|yang/M|yapok|yapping|yardarm/MS|yardstick/MS|yarn/MS|yaupon
yawmeter|yawp/DRSG|ye/RST|yean/DSG|yearling/MS|yearning/MY|yeld|yellowtail/S|yellowy|yeoman/MY|yes/MS|yest/R|yet|yield/JSGMD|yipe|yipping
yobbo/S|yodle|yogic|yolk/MDS|yonks|young/TMR|younker/S|youth/MN|yow|ytterbite|yttrium/M|yucky/TR|yukky|yum|yuppiedom|z/DNXTGJ
zaibatsu|zanily|zap/SM|zapping|zarf/S|zeal/M|zebrawood/S|zedoary|zenana|zenned|zero/MDHSG|zeugmatic|zig/S|zigzagger|zinc/MS|zincking
zinfandel/M|zingy/RT|zip/US|zippy/TR|zit/SM|zizith|zodiac/MS|zombielike|zone/AGDS|zooid/S|zoologic|zoom/MDSG|zoon|zoophilous|zoospore/S|zootsuiter
zounds|zugzwang|zygodactyl|zygoses|zygotene/S|zymometer|zymurgy/M|a|an|the|and|or|but|if|in|on
at|to|for|of|with|by|from|is|are|was|were|be|been|being|have|has
had|do|does|did|can|could|will|would|shall|should|may|might|must|now|today|over
modern|jump/SMDG|test/SMDG|check/SMDG|example/SM|this|it|we|he|she|they|document/SM|paragraph/MDG|paragraphs|table/SM|layout/SM
engine/SM|font/SM|render/SDG|receive/SGD|separate/SGDY|achieve/SGD|believe/SGD|occurrence/SM|necessary/Y|algorithm/SM|architecture/SM|benchmark/SMDG|conformance/M|hyphenation/M|university/SM|hour/SM
honest/Y|unique/Y|world/SM|hello|quick/Y|brown|fox/SM|able|gone|think|lab/SM|user/SM|bump/SM|dump/SM|cover/SM|code/SMR"##;

pub(crate) fn unpack_embedded_en_us_dic() -> String {
    let mut out = String::with_capacity(EMBEDDED_EN_US_PACKED_STEMS.len() + 32);
    out.push_str(EMBEDDED_EN_US_HEADER_COUNT);
    out.push('\n');
    for ch in EMBEDDED_EN_US_PACKED_STEMS.chars() {
        if ch == '|' {
            out.push('\n');
        } else if ch != '\r' {
            out.push(ch);
        }
    }
    out.push('\n');
    out
}
