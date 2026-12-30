// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

// Exercise the Rust defaults and the real UI together without an audio device.
const assert = require('node:assert/strict');
const { execFileSync } = require('node:child_process');
const { copyFileSync, mkdtempSync, readFileSync } = require('node:fs');
const { tmpdir } = require('node:os');
const { join } = require('node:path');
const vm = require('node:vm');

const temp = mkdtempSync(join(process.env.RUNNER_TEMP || tmpdir(), 'cDuck-'));
const exe = join(temp, 'cDuck.exe');
copyFileSync(process.argv[2], exe);
execFileSync(exe, ['--settings'], {
  cwd: temp, env: { ...process.env, CDUCK_DATA_DIR: temp }, windowsHide: true, timeout: 10000
});
const settings = JSON.parse(readFileSync(join(temp, 'settings.json'), 'utf8'));
assert.equal(settings.accent, 'gold');
assert.equal(settings.showIndicator, false);
assert.equal(settings.soundStyle, 'glass');
assert.equal(settings.soundVolume, 100);
assert.equal(settings.indicator.confirmationMs, 2000);
assert.equal(settings.savedVersion, readFileSync('Cargo.toml', 'utf8').match(/^version = "([^"]+)"/m)[1]);
assert.deepEqual(settings.customSounds, {on: null, off: null});

// Load the desktop scripts in page order with only the IDs from the actual HTML.
// Capture messages so no audio, startup shortcuts or real preferences change.
const html = readFileSync('ui/index.html', 'utf8');
const controls = new Map([...html.matchAll(/\sid="([^"]+)"/g)].map(([, id]) => [id, {}]));
const messages = [];
const context = vm.createContext({
  document: { body: { dataset: {} }, getElementById: id => controls.get(id) },
  window: { ipc: { postMessage: data => messages.push(JSON.parse(data)) } }
});
for (const [, file] of html.matchAll(/<script src="([^"]+)"/g)) {
  vm.runInContext(readFileSync(join('ui', file), 'utf8'), context, { filename: file });
}

// A profile created in the UI should match the one generated on first launch.
const defaults = vm.runInContext('JSON.stringify(blankProfile("Default"))', context);
assert.deepEqual(JSON.parse(defaults), settings.profiles[settings.active]);
assert.deepEqual(JSON.parse(vm.runInContext('JSON.stringify(defaultToggleKey)', context)), settings.toggleKey);
assert.deepEqual(JSON.parse(vm.runInContext('JSON.stringify(indicatorDefaults)', context)), settings.indicator);
assert.deepEqual(JSON.parse(vm.runInContext('JSON.stringify(indicatorEventDefaults)', context)), settings.indicatorEvents);
assert.equal(vm.runInContext('indicatorLayout(indicatorDefaults)', context), 'Full');
assert.equal(vm.runInContext('indicatorLayout({...indicatorDefaults, title:false, source:false, bar:false})', context), 'Compact');
assert.equal(vm.runInContext('indicatorLayout({...indicatorDefaults, icon:false})', context), 'Custom');
controls.get('settings').onclick();
controls.get('enable').onchange({ target: { checked: false } });
controls.get('test').onclick();
assert.deepEqual(messages, [
  { type: 'ready' }, { type: 'preferences' }, { type: 'enable', enabled: false }, { type: 'test' }
]);
console.log('Portable settings creation, UI defaults and desktop controls passed.');
