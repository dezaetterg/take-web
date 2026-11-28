use serde::{Deserialize, Serialize};

pub const SUPPORTED_SOURCE_LANGS: &[(&str, &str)] = &[
    ("auto", "translate_lang_auto"),
    ("en", "translate_lang_en"),
    ("ru", "translate_lang_ru"),
    ("de", "translate_lang_de"),
    ("fr", "translate_lang_fr"),
    ("es", "translate_lang_es"),
    ("zh", "translate_lang_zh"),
    ("ja", "translate_lang_ja"),
];

pub const SUPPORTED_TARGET_LANGS: &[(&str, &str)] = &[
    ("ru", "translate_lang_ru"),
    ("en", "translate_lang_en"),
    ("de", "translate_lang_de"),
    ("fr", "translate_lang_fr"),
    ("es", "translate_lang_es"),
    ("zh", "translate_lang_zh"),
    ("ja", "translate_lang_ja"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BergamotFileRole {
    WasmGlue,
    WasmBinary,
    Model,
    Lex,
    Vocab,
    SrcVocab,
    TrgVocab,
}

#[derive(Debug, Clone, Copy)]
pub struct BergamotAsset {
    pub role: BergamotFileRole,
    pub filename: &'static str,
    pub size: u64,
    pub sha256: &'static str,
    pub primary_url: &'static str,
    pub fallback_url: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct BergamotModelSpec {
    pub pair: &'static str,
    pub source_lang: &'static str,
    pub target_lang: &'static str,
    pub version: &'static str,
    pub files: &'static [BergamotAsset],
}

impl BergamotModelSpec {
    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

pub const WASM_RUNTIME_ASSETS: &[BergamotAsset] = &[
    BergamotAsset {
        role: BergamotFileRole::WasmGlue,
        filename: "bergamot-translator-worker.js",
        size: 80_474,
        sha256: "748b2418418a2ffc6e70721aeb10098d8e6fb589ea156b91f4ae8bc3490d8f7a",
        primary_url: "https://cdn.jsdelivr.net/npm/@browsermt/bergamot-translator@0.4.9/worker/bergamot-translator-worker.js",
        fallback_url: "https://unpkg.com/@browsermt/bergamot-translator@0.4.9/worker/bergamot-translator-worker.js",
    },
    BergamotAsset {
        role: BergamotFileRole::WasmBinary,
        filename: "bergamot-translator-worker.wasm",
        size: 5_174_294,
        sha256: "95a2b58dd6773bf1b3f345d71f9149928b9f75f4ec9c9064c0b3e42c298671b2",
        primary_url: "https://cdn.jsdelivr.net/npm/@browsermt/bergamot-translator@0.4.9/worker/bergamot-translator-worker.wasm",
        fallback_url: "https://unpkg.com/@browsermt/bergamot-translator@0.4.9/worker/bergamot-translator-worker.wasm",
    },
];

const EN_RU_FILES: &[BergamotAsset] = &[
    BergamotAsset {
        role: BergamotFileRole::Model,
        filename: "model.enru.intgemm.alphas.bin",
        size: 17_141_051,
        sha256: "01db60f75a54ef39c617cbdfdd78759a6a216576efa9a9088da8a6433d90af77",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/0ed2208e-01d5-4251-9fcd-5ad2167ba456.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/0ed2208e-01d5-4251-9fcd-5ad2167ba456.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Lex,
        filename: "lex.50.50.enru.s2t.bin",
        size: 2_768_468,
        sha256: "3587f93c10c1d457f874c2ba7ff4d5e2686fdaf7f3fd179cfefeacab3c6990b9",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/0a9c0bc3-19a7-4b0a-9f9c-f8494a0e59f9.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/0a9c0bc3-19a7-4b0a-9f9c-f8494a0e59f9.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Vocab,
        filename: "vocab.enru.spm",
        size: 904_455,
        sha256: "56ee63e14e8cb926c394242adc3ed7cc602644c3d33058cff2ce2959d52a6258",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/d410fe5f-3f5d-4af6-9841-ca55beab47f7.spm",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/d410fe5f-3f5d-4af6-9841-ca55beab47f7.spm",
    },
];

const RU_EN_FILES: &[BergamotAsset] = &[
    BergamotAsset {
        role: BergamotFileRole::Model,
        filename: "model.ruen.intgemm.alphas.bin",
        size: 17_141_051,
        sha256: "b1d85c13cfbb05e1d326dd6f0fb5ef270a2011b547450260f96567a93f446c94",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/466ccac8-f8c7-4fee-81ee-477a1f817f1c.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/466ccac8-f8c7-4fee-81ee-477a1f817f1c.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Lex,
        filename: "lex.50.50.ruen.s2t.bin",
        size: 4_483_844,
        sha256: "f654693577505fd38b1f3d220cdd4ffffbb45afb900a60cf751f0724eadc74e0",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/fe5156a8-ab98-4597-84c5-f1248eda4770.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/fe5156a8-ab98-4597-84c5-f1248eda4770.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Vocab,
        filename: "vocab.ruen.spm",
        size: 905_257,
        sha256: "93bdc941b16e523695c319f74778bca9fd8b75a25ad75020cdc98aef74cdc0fc",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/40916383-0537-4869-992a-6606ee0cfb97.spm",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/40916383-0537-4869-992a-6606ee0cfb97.spm",
    },
];

const EN_DE_FILES: &[BergamotAsset] = &[
    BergamotAsset {
        role: BergamotFileRole::Model,
        filename: "model.ende.intgemm.alphas.bin",
        size: 17_140_835,
        sha256: "b3e980d6602ab0bdfe8d9315cb5fc282a16bb1c8dccf38e70945c584551c4318",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/8a830d1c-e167-4238-8473-4065c65c02d2.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/8a830d1c-e167-4238-8473-4065c65c02d2.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Lex,
        filename: "lex.50.50.ende.s2t.bin",
        size: 3_943_644,
        sha256: "f03eb8245042feb7a5800815b8d0dc215d7a60691632405b65c461d250cedbe6",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/db204e54-8565-4bba-aa52-1e857bcc68a5.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/db204e54-8565-4bba-aa52-1e857bcc68a5.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Vocab,
        filename: "vocab.ende.spm",
        size: 784_269,
        sha256: "417668f2ed297970febafb5b079a9d5ebc4ed0b3550ac8386d67a90473a09bd7",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/a5117ec6-0b87-4ae1-9c2e-5151de59af1d.spm",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/a5117ec6-0b87-4ae1-9c2e-5151de59af1d.spm",
    },
];

const DE_EN_FILES: &[BergamotAsset] = &[
    BergamotAsset {
        role: BergamotFileRole::Model,
        filename: "model.deen.intgemm.alphas.bin",
        size: 17_140_837,
        sha256: "1980225d00dc5645491777accff5b3c9d20b92eff67a25135f1cf8fe2ed8fb8f",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/8e3df11a-c2fc-422a-bc2d-ae234dab44c9.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/8e3df11a-c2fc-422a-bc2d-ae234dab44c9.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Lex,
        filename: "lex.50.50.deen.s2t.bin",
        size: 5_047_568,
        sha256: "2f7c0f7bbce97ae5b52454074a892ba7b7610fb98e3c5d341e4ca79f0850c4de",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/e2f7beb4-b45d-49da-b83e-ff421ad1268c.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/e2f7beb4-b45d-49da-b83e-ff421ad1268c.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Vocab,
        filename: "vocab.deen.spm",
        size: 784_269,
        sha256: "417668f2ed297970febafb5b079a9d5ebc4ed0b3550ac8386d67a90473a09bd7",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/9fb51529-8473-4138-a9e0-0a588ab574f0.spm",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/9fb51529-8473-4138-a9e0-0a588ab574f0.spm",
    },
];

const EN_FR_FILES: &[BergamotAsset] = &[
    BergamotAsset {
        role: BergamotFileRole::Model,
        filename: "model.enfr.intgemm.alphas.bin",
        size: 17_140_961,
        sha256: "0678019c4d74c8c81d2de17e3e58d3aba5f5eb48f5595d9240c17f69d30461de",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/762a23ff-317e-4f0d-95ff-e9d95674a521.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/762a23ff-317e-4f0d-95ff-e9d95674a521.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Lex,
        filename: "lex.50.50.enfr.s2t.bin",
        size: 7_886_500,
        sha256: "38fb44bad1fd5f1e6bfdcf15cc8baa09d61aad2a4f9c587914e24e7b5c25c32c",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/7178ceaa-3ae6-49cb-a7f0-a72bdded2d9b.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/7178ceaa-3ae6-49cb-a7f0-a72bdded2d9b.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Vocab,
        filename: "vocab.enfr.spm",
        size: 831_382,
        sha256: "4c84b95b62c930f0791466d73eb996841eef474c96d0c2f0e6c6d80640f2005a",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/808114a9-eff2-47c3-a981-b7119105c40c.spm",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/808114a9-eff2-47c3-a981-b7119105c40c.spm",
    },
];

const FR_EN_FILES: &[BergamotAsset] = &[
    BergamotAsset {
        role: BergamotFileRole::Model,
        filename: "model.fren.intgemm.alphas.bin",
        size: 17_140_961,
        sha256: "185f76d24c2d400fe4ea0cb2487df77722641b97a3ef10633872e8a7fdf40e09",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/e8e44aae-f20c-48c7-89c8-dade397a5858.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/e8e44aae-f20c-48c7-89c8-dade397a5858.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Lex,
        filename: "lex.50.50.fren.s2t.bin",
        size: 8_818_768,
        sha256: "3148abf21ea98a4d69d0e4504e0d68a6c060204a9b9a39b76855aee1d5b2c8ea",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/75287f2c-8f15-4045-a435-ec1b9394d973.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/75287f2c-8f15-4045-a435-ec1b9394d973.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Vocab,
        filename: "vocab.fren.spm",
        size: 831_382,
        sha256: "4c84b95b62c930f0791466d73eb996841eef474c96d0c2f0e6c6d80640f2005a",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/3096e2ad-89fe-4f9b-aac7-57f011bd4c49.spm",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/3096e2ad-89fe-4f9b-aac7-57f011bd4c49.spm",
    },
];

const EN_ES_FILES: &[BergamotAsset] = &[
    BergamotAsset {
        role: BergamotFileRole::Model,
        filename: "model.enes.intgemm.alphas.bin",
        size: 17_140_755,
        sha256: "fa7460037a3163e03fe1d23602f964bff2331da6ee813637e092ddf37156ef53",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/50fbae09-5219-4393-ad75-28b23f44a17d.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/50fbae09-5219-4393-ad75-28b23f44a17d.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Lex,
        filename: "lex.50.50.enes.s2t.bin",
        size: 3_347_104,
        sha256: "3a113d713dec3cf1d12bba5b138ae616e28bba4bbc7fe7fd39ba145e26b86d7f",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/d2d8de5b-b41e-4eb0-b978-dd48725e3e77.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/d2d8de5b-b41e-4eb0-b978-dd48725e3e77.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Vocab,
        filename: "vocab.enes.spm",
        size: 825_463,
        sha256: "909b1eea1face0d7f90a474fe29a8c0fef8d104b6e41e65616f864c964ba8845",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/e9c774ba-69ff-4951-8783-895aeeb05439.spm",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/e9c774ba-69ff-4951-8783-895aeeb05439.spm",
    },
];

const ES_EN_FILES: &[BergamotAsset] = &[
    BergamotAsset {
        role: BergamotFileRole::Model,
        filename: "model.esen.intgemm.alphas.bin",
        size: 17_140_755,
        sha256: "4b6b7f451094aaa447d012658af158ffc708fc8842dde2f871a58404f5457fe0",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/9ee26e91-9b52-44ba-8d30-c0230dd587b2.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/9ee26e91-9b52-44ba-8d30-c0230dd587b2.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Lex,
        filename: "lex.50.50.esen.s2t.bin",
        size: 3_860_888,
        sha256: "f11a2c23ef85ab1fee1c412b908d69bc20d66fd59faa8f7da5a5f0347eddf969",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/54c5d8e2-3900-4a31-860e-8a18f7d028b5.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/54c5d8e2-3900-4a31-860e-8a18f7d028b5.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Vocab,
        filename: "vocab.esen.spm",
        size: 825_463,
        sha256: "909b1eea1face0d7f90a474fe29a8c0fef8d104b6e41e65616f864c964ba8845",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/cab5e093-7b55-47ea-a247-9747cc0109e3.spm",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/cab5e093-7b55-47ea-a247-9747cc0109e3.spm",
    },
];

const EN_ZH_FILES: &[BergamotAsset] = &[
    BergamotAsset {
        role: BergamotFileRole::Model,
        filename: "model.enzh.intgemm.alphas.bin",
        size: 42_992_955,
        sha256: "ce4486f728641a36269a245248dcb53405e76d96d9eba68dcb4172f29521e092",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/ff689b9c-0ab6-4562-bfa5-6902a94523bd.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/ff689b9c-0ab6-4562-bfa5-6902a94523bd.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Lex,
        filename: "lex.50.50.enzh.s2t.bin",
        size: 6_506_248,
        sha256: "4a5e5827788060f1d718a8132b69440929387514a045796e9b77f935db68c055",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/3719cb80-29be-4a9d-b5c0-25500c95f822.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/3719cb80-29be-4a9d-b5c0-25500c95f822.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::SrcVocab,
        filename: "srcvocab.enzh.spm",
        size: 806_952,
        sha256: "bd9b65504acc6d9726dd281f7defc2adb7c2c22d0688fe2f84697de25197c8c5",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/57b4392b-58f1-448f-b968-857e99e1a501.spm",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/57b4392b-58f1-448f-b968-857e99e1a501.spm",
    },
    BergamotAsset {
        role: BergamotFileRole::TrgVocab,
        filename: "trgvocab.enzh.spm",
        size: 772_004,
        sha256: "aded6993c36e440284d11cec3f6b8aef9c0e43188a772d80be342a713adf223d",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/0c8d28e9-8bbd-4570-8cf6-1188fee24d2b.spm",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/0c8d28e9-8bbd-4570-8cf6-1188fee24d2b.spm",
    },
];

const ZH_EN_FILES: &[BergamotAsset] = &[
    BergamotAsset {
        role: BergamotFileRole::Model,
        filename: "model.zhen.intgemm.alphas.bin",
        size: 25_461_051,
        sha256: "4465041a02ecc3976f899bc2ca73181c5a3e3b286c672a72da37972262a08f87",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/f669d62a-12c8-46fa-b029-0f047fe6afc6.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/f669d62a-12c8-46fa-b029-0f047fe6afc6.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Lex,
        filename: "lex.50.50.zhen.s2t.bin",
        size: 7_556_580,
        sha256: "37e2f2feb3382155cbb750dd17d925f28a73c9ca2cd9d246f977c2b1c1928f1b",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/f22c4dcb-85b2-442a-bfe0-096d207c7bea.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/f22c4dcb-85b2-442a-bfe0-096d207c7bea.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Vocab,
        filename: "vocab.zhen.spm",
        size: 1_332_993,
        sha256: "81e49ac79fd15d0cf95a0c6d190f8f77815c914598759ef9b2952048bb837506",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/1252ca3b-1520-4b62-891c-3652cab82637.spm",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/1252ca3b-1520-4b62-891c-3652cab82637.spm",
    },
];

const EN_JA_FILES: &[BergamotAsset] = &[
    BergamotAsset {
        role: BergamotFileRole::Model,
        filename: "model.enja.intgemm.alphas.bin",
        size: 43_849_787,
        sha256: "59ae659f9bb63e4f81f474fe3c03d3f4499434b5f9e779fab7c12a45f31fd562",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/4e19636e-4644-4072-8a05-9ef695d4a3ae.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/4e19636e-4644-4072-8a05-9ef695d4a3ae.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Lex,
        filename: "lex.50.50.enja.s2t.bin",
        size: 4_128_360,
        sha256: "edfb7eb47b98a2689b804ab3614c31b24f1257aa54b1154da3d85e1ae8152d9f",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/87258444-8fac-4d3c-a175-9275e9d10ffa.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/87258444-8fac-4d3c-a175-9275e9d10ffa.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::SrcVocab,
        filename: "srcvocab.enja.spm",
        size: 796_275,
        sha256: "970c98d174fc01e0339fbabbf45af36a4be3f26f819ec1a5ea1189f71e091889",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/cdea5422-fe0d-4941-a653-ca090423e8f8.spm",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/cdea5422-fe0d-4941-a653-ca090423e8f8.spm",
    },
    BergamotAsset {
        role: BergamotFileRole::TrgVocab,
        filename: "trgvocab.enja.spm",
        size: 827_144,
        sha256: "3b3d9f8f3a034d98d0a476f1794fa79c01e4e98a967ceb6777a66ba2d03ec1e1",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/5c1a663f-5736-4100-b681-c6737fe79cb5.spm",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/5c1a663f-5736-4100-b681-c6737fe79cb5.spm",
    },
];

const JA_EN_FILES: &[BergamotAsset] = &[
    BergamotAsset {
        role: BergamotFileRole::Model,
        filename: "model.jaen.intgemm.alphas.bin",
        size: 43_977_787,
        sha256: "3a603e20bfe1be86071913f9e23ab5129075bc0a8490151020ac4821e4f17302",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/2b066368-11b5-4cee-92e8-e6156b334f80.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/2b066368-11b5-4cee-92e8-e6156b334f80.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Lex,
        filename: "lex.50.50.jaen.s2t.bin",
        size: 9_348_172,
        sha256: "525f412f0d210536c2933c78ae395fa0bf2b5ee6cc5dda61ebc2e79410ebaee4",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/4e6b3270-8a2f-491d-b717-f99749328622.bin",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/4e6b3270-8a2f-491d-b717-f99749328622.bin",
    },
    BergamotAsset {
        role: BergamotFileRole::Vocab,
        filename: "vocab.jaen.spm",
        size: 1_443_222,
        sha256: "5cb217758bae05877bb3f0c2f612e4e7c1e4cb03c10db11f4a47098d7ae62919",
        primary_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/6f4898e3-ebaa-4a79-a1af-93a4f65b96fa.spm",
        fallback_url: "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models/6f4898e3-ebaa-4a79-a1af-93a4f65b96fa.spm",
    },
];

pub const MODEL_CATALOG: &[BergamotModelSpec] = &[
    BergamotModelSpec {
        pair: "en-ru",
        source_lang: "en",
        target_lang: "ru",
        version: "1.0a2",
        files: EN_RU_FILES,
    },
    BergamotModelSpec {
        pair: "ru-en",
        source_lang: "ru",
        target_lang: "en",
        version: "1.0a2",
        files: RU_EN_FILES,
    },
    BergamotModelSpec {
        pair: "en-de",
        source_lang: "en",
        target_lang: "de",
        version: "1.0",
        files: EN_DE_FILES,
    },
    BergamotModelSpec {
        pair: "de-en",
        source_lang: "de",
        target_lang: "en",
        version: "1.0",
        files: DE_EN_FILES,
    },
    BergamotModelSpec {
        pair: "en-fr",
        source_lang: "en",
        target_lang: "fr",
        version: "1.0",
        files: EN_FR_FILES,
    },
    BergamotModelSpec {
        pair: "fr-en",
        source_lang: "fr",
        target_lang: "en",
        version: "1.0",
        files: FR_EN_FILES,
    },
    BergamotModelSpec {
        pair: "en-es",
        source_lang: "en",
        target_lang: "es",
        version: "1.0",
        files: EN_ES_FILES,
    },
    BergamotModelSpec {
        pair: "es-en",
        source_lang: "es",
        target_lang: "en",
        version: "1.0",
        files: ES_EN_FILES,
    },
    BergamotModelSpec {
        pair: "en-zh",
        source_lang: "en",
        target_lang: "zh",
        version: "2.0",
        files: EN_ZH_FILES,
    },
    BergamotModelSpec {
        pair: "zh-en",
        source_lang: "zh",
        target_lang: "en",
        version: "2.0a1",
        files: ZH_EN_FILES,
    },
    BergamotModelSpec {
        pair: "en-ja",
        source_lang: "en",
        target_lang: "ja",
        version: "2.3",
        files: EN_JA_FILES,
    },
    BergamotModelSpec {
        pair: "ja-en",
        source_lang: "ja",
        target_lang: "en",
        version: "2.1",
        files: JA_EN_FILES,
    },
];
