import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';

// Exercise the actual shipped readiness code with unavailable, delayed and lost
// devices. Shorten timers rather than waiting for Android backoff in unit tests.
const source = await readFile(new URL('../../crates/viewer/src/web_recovery.rs', import.meta.url), 'utf8');
const javascript = source.split('inline_js = r#"')[1].split('"#)]')[0];
const {waitForGpuReady, viewerStarted} = await import('data:text/javascript;base64,' + Buffer.from(javascript).toString('base64'));

test('graphics readiness waits for usable work and stops after bounded failures', async () => {
    const saved = new Map(['navigator', 'document', 'GPUBufferUsage', 'setTimeout', 'console'].map(key => [key, Object.getOwnPropertyDescriptor(globalThis, key)]));
    const nativeTimer = globalThis.setTimeout;
    let notice;
    const element = () => ({style: {}, append() {}, textContent: '', remove() { notice = undefined; }});
    Object.defineProperty(globalThis, 'document', {configurable: true, value: {
        getElementById() { return notice; },
        createElement: element,
        body: {append(node) { notice = node; }},
    }});
    Object.defineProperty(globalThis, 'GPUBufferUsage', {configurable: true, value: {COPY_DST: 8}});
    Object.defineProperty(globalThis, 'setTimeout', {configurable: true, value: (fn) => nativeTimer(fn, 0)});
    Object.defineProperty(globalThis, 'console', {configurable: true, value: {info() {}, warn() {}}});
    let attempts = 0;
    let destroyed = 0;
    const adapter = (work = () => Promise.resolve()) => ({
        async requestDevice() {
            return {
                createBuffer() { return {destroy() {}}; },
                queue: {writeBuffer() {}, onSubmittedWorkDone: work},
                destroy() { destroyed++; },
            };
        },
    });
    const setAdapter = (requestAdapter) => Object.defineProperty(globalThis, 'navigator', {configurable: true, value: {gpu: {requestAdapter}}});
    try {
        setAdapter(async () => { attempts++; return attempts < 3 ? null : adapter(); });
        assert.equal(await waitForGpuReady(), true);
        viewerStarted();
        assert.equal(attempts, 3);
        assert.equal(destroyed, 1);
        assert.equal(notice, undefined);

        attempts = 0;
        setAdapter(async () => { attempts++; return null; });
        assert.equal(await waitForGpuReady(), false);
        assert.equal(attempts, 5);
        assert.match(notice.message.textContent, /WebGPU adapter failed after several attempts/);

        destroyed = 0;
        setAdapter(async () => adapter(() => Promise.reject(new Error('Device lost'))));
        assert.equal(await waitForGpuReady(), false);
        assert.equal(destroyed, 5);

        destroyed = 0;
        setAdapter(async () => adapter(() => new Promise(() => {})));
        assert.equal(await waitForGpuReady(), false);
        assert.equal(destroyed, 5);
    } finally {
        for (const [key, descriptor] of saved) {
            if (descriptor) Object.defineProperty(globalThis, key, descriptor);
            else delete globalThis[key];
        }
    }
});
