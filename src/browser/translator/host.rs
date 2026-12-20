pub const TRANSLATOR_HOST_HTML: &str = r#"<!DOCTYPE html>
<html>
<head>
<meta charset="utf-8">
<title>TakeWeb Bergamot Host</title>
</head>
<body>
<script src="take://translator/host.js"></script>
</body>
</html>
"#;

pub const TRANSLATOR_HOST_JS: &str = r#"
(function() {
    'use strict';

    const IS_PRIVATE_HOST = String(window.location && window.location.search || '').includes('private=1');

    const GEMM_TO_FALLBACK_FUNCTIONS_MAP = {
        int8_prepare_a: 'int8PrepareAFallback',
        int8_prepare_b: 'int8PrepareBFallback',
        int8_prepare_b_from_transposed: 'int8PrepareBFromTransposedFallback',
        int8_prepare_b_from_quantized_transposed: 'int8PrepareBFromQuantizedTransposedFallback',
        int8_prepare_bias: 'int8PrepareBiasFallback',
        int8_multiply_and_add_bias: 'int8MultiplyAndAddBiasFallback',
        int8_select_columns_of_b: 'int8SelectColumnsOfBFallback'
    };

    const MODEL_CONFIG = [
        'beam-size: 1',
        'normalize: 1.0',
        'word-penalty: 0',
        'cpu-threads: 0',
        'gemm-precision: int8shiftAlphaAll',
        'skip-cost: true',
        'alignment: soft',
        'quiet: true',
        'quiet-translation: true',
        'max-length-break: 128',
        'mini-batch-words: 1024',
        'workspace: 128',
        'max-length-factor: 2.0',
        ''
    ].join('\n');

    function postHostIpc(payload) {
        try {
            if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.takeTranslatorHost) {
                window.webkit.messageHandlers.takeTranslatorHost.postMessage(JSON.stringify(payload));
            }
        } catch (err) {
            console.error('[BergamotHost] IPC post failed:', err);
        }
    }

    function loadScript(src) {
        return new Promise((resolve, reject) => {
            const s = document.createElement('script');
            s.src = src;
            s.async = true;
            s.onload = () => {
                s.remove();
                resolve();
            };
            s.onerror = () => {
                s.remove();
                reject(new Error('Failed to load script: ' + src));
            };
            document.head.appendChild(s);
        });
    }

    async function fetchBinaryBuffer(url) {
        const resp = await fetch(url);
        if (!resp.ok) {
            throw new Error('Failed to fetch ' + url + ': HTTP ' + resp.status);
        }
        return await resp.arrayBuffer();
    }

    function prepareAlignedMemoryFromBuffer(Module, arrayBuf, alignment) {
        const src = new Uint8Array(arrayBuf);
        const memory = new Module.AlignedMemory(src.byteLength, alignment);
        memory.getByteArrayView().set(src);
        return memory;
    }

    let runtimePromise = null;
    let wasmModule = null;
    let blockingService = null;
    const loadedModels = new Map();
    const loadingModels = new Map();
    let jobQueue = Promise.resolve();

    function ensureRuntime() {
        if (blockingService && wasmModule) {
            return Promise.resolve();
        }
        if (runtimePromise) {
            return runtimePromise;
        }
        runtimePromise = (async () => {
            const wasmBuf = await fetchBinaryBuffer('take-bergamot://wasm/bergamot-translator-worker.wasm');
            const wasmBytes = new Uint8Array(wasmBuf);

            await new Promise((resolve, reject) => {
                const Module = {
                    wasmBinary: wasmBytes,
                    instantiateWasm(info, accept) {
                        try {
                            const wasmGemm = Object.fromEntries(
                                Object.entries(GEMM_TO_FALLBACK_FUNCTIONS_MAP).map(([key, name]) => [
                                    key,
                                    function () {
                                        const result = Module.asm[name].apply(null, arguments);
                                        return result;
                                    }
                                ])
                            );
                            WebAssembly.instantiate(wasmBytes, {
                                ...info,
                                wasm_gemm: wasmGemm
                            }).then((result) => {
                                accept(result.instance || result);
                            }).catch(reject);
                        } catch (err) {
                            reject(err);
                        }
                        return {};
                    },
                    onRuntimeInitialized() {
                        try {
                            blockingService = new Module.BlockingService({
                                cacheSize: IS_PRIVATE_HOST ? 0 : 16384
                            });
                            wasmModule = Module;
                            resolve();
                        } catch (err) {
                            reject(err);
                        }
                    },
                    onAbort(what) {
                        reject(new Error('Bergamot WASM aborted: ' + what));
                    }
                };
                window.Module = Module;
                loadScript('take://translator/bergamot-translator-worker.js').catch(reject);
            });
        })().catch((err) => {
            runtimePromise = null;
            throw err;
        });

        return runtimePromise;
    }

    async function ensureModel(pair) {
        if (loadedModels.has(pair)) {
            return loadedModels.get(pair);
        }
        if (loadingModels.has(pair)) {
            return await loadingModels.get(pair);
        }
        const p = (async () => {
            await ensureRuntime();
            const manifestResp = await fetch('take-bergamot://models/' + encodeURIComponent(pair) + '/manifest.json');
            if (!manifestResp.ok) {
                throw new Error('Model manifest missing for ' + pair + ': HTTP ' + manifestResp.status);
            }
            const data = await manifestResp.json();
            if (!data || !data.model || !data.lex || !Array.isArray(data.vocabs) || data.vocabs.length === 0) {
                throw new Error('Model payload missing for ' + pair);
            }
            const [modelBuf, lexBuf, ...vocabBufs] = await Promise.all([
                fetchBinaryBuffer(data.model),
                fetchBinaryBuffer(data.lex),
                ...data.vocabs.map((url) => fetchBinaryBuffer(url))
            ]);
            const modelMem = prepareAlignedMemoryFromBuffer(wasmModule, modelBuf, 256);
            const lexMem = prepareAlignedMemoryFromBuffer(wasmModule, lexBuf, 64);
            const vocabs = new wasmModule.AlignedMemoryList();
            for (let i = 0; i < vocabBufs.length; i++) {
                const vocabMem = prepareAlignedMemoryFromBuffer(wasmModule, vocabBufs[i], 64);
                vocabs.push_back(vocabMem);
            }

            const model = new wasmModule.TranslationModel(
                MODEL_CONFIG,
                modelMem,
                lexMem,
                vocabs,
                null
            );
            loadedModels.set(pair, model);
            loadingModels.delete(pair);
            return model;
        })().catch((err) => {
            loadingModels.delete(pair);
            throw err;
        });

        loadingModels.set(pair, p);
        return await p;
    }

    async function executeJob(job) {
        await ensureRuntime();
        for (let i = 0; i < job.pairs.length; i++) {
            await ensureModel(job.pairs[i]);
        }

        const texts = job.texts || [];
        if (texts.length === 0) {
            return [];
        }

        const input = new wasmModule.VectorString();
        const options = new wasmModule.VectorResponseOptions();
        const useHtml = Boolean(job.isHtml);
        for (let i = 0; i < texts.length; i++) {
            input.push_back(String(texts[i]));
            options.push_back({ alignment: false, html: useHtml, qualityScores: false });
        }

        let responses = null;
        try {
            if (job.isPivot && job.pairs.length === 2) {
                const m1 = loadedModels.get(job.pairs[0]);
                const m2 = loadedModels.get(job.pairs[1]);
                responses = blockingService.translateViaPivoting(m1, m2, input, options);
            } else {
                const m1 = loadedModels.get(job.pairs[0]);
                responses = blockingService.translate(m1, input, options);
            }

            const out = [];
            for (let i = 0; i < texts.length; i++) {
                out.push(responses.get(i).getTranslatedText());
            }
            return out;
        } finally {
            if (responses) {
                responses.delete();
            }
            input.delete();
            options.delete();
        }
    }

    window.__bergamotHost = {
        runJob(job) {
            jobQueue = jobQueue.then(async () => {
                try {
                    const translations = await executeJob(job);
                    postHostIpc({
                        type: 'jobDone',
                        requestId: job.requestId,
                        translations
                    });
                } catch (err) {
                    console.error('[BergamotHost] Job failed:', err);
                    postHostIpc({
                        type: 'jobError',
                        requestId: job.requestId,
                        error: (err && err.message) ? err.message : String(err)
                    });
                }
            });
        },
        evictModels() {
            loadedModels.forEach((model) => {
                try { model.delete(); } catch (_) {}
            });
            loadedModels.clear();
        }
    };

    postHostIpc({ type: 'hostReady' });
})();
"#;
