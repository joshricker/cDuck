// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

'use strict';

// The Windows host owns the settings file, audio meters and mixer.
// Only send user actions. Incoming samples update existing DOM nodes in place.
const $ = id => document.getElementById(id);
const defaultMic = { id: 'input:default', name: 'Default communications mic' };
const discord = { id: 'app:discord.exe', name: 'Discord.exe' };
const trigger = ({id, name}) => ({
  id, name, enabled: true, directInput: false, isolateApp: id === discord.id,
  thresholdDb: -38, smoothingMs: 30, gainDb: 0, reduction: null
});
const target = ({id, name}) => ({ id, name, enabled: true, min: 0, max: 100, thresholdDb: -80 });
const blankProfile = name => ({
  name, mode: 'all', triggers: [trigger(discord), trigger(defaultMic)], pushToTalk: null, targets: [], exclusions: [],
  reduction: 80, attackMs: 100, holdMs: 500, releaseMs: 750, confirmMs: 40, curve: 'smooth'
});

let settings;
let appearanceDraft;
let frame = { enabled: $('enable').checked, sources: [], firing: [] };
let sources = new Map();
let targetKey;
let triggerRows = [];
let targetRows = [];
const profile = () => settings.profiles[settings.active];
const find = (list, id) => list.find(s => s.id === id);
const appName = source => source.name.replace(/\.exe$/i, '');
const sourceIcon = source => {
  if (source.id.startsWith('input:')) return 'mic';
  if (source.id === 'system') return 'sound';
  return /discord|teamspeak|mumble|teams\.exe/i.test(source.name) ? 'chat' : 'app';
};

function send(type, data = {}) {
  window.ipc.postMessage(JSON.stringify({type, ...data}));
}

function save(redraw = true) {
  clearTriggerUndo();
  send('save', {settings});
  if (redraw) render();
}

function element(tag, cls, text) {
  const el = document.createElement(tag);
  if (cls) el.className = cls;
  if (text !== undefined) el.textContent = text;
  return el;
}

function icon(name) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  const use = document.createElementNS(svg.namespaceURI, 'use');
  use.setAttribute('href', '#i-' + name);
  svg.setAttribute('aria-hidden', 'true');
  svg.append(use);
  return svg;
}

function button(text, action, cls, symbol) {
  const b = element('button', cls);
  b.type = 'button';
  if (symbol) b.append(icon(symbol));
  if (text) b.append(document.createTextNode(text));
  b.onclick = action;
  return b;
}

function tool(title, symbol, action) {
  const b = button('', action, 'icon-button', symbol);
  b.title = title;
  b.setAttribute('aria-label', title);
  return b;
}

function toggle(label, checked, action) {
  const input = element('input', 'switch');
  input.type = 'checkbox';
  input.role = 'switch';
  input.title = label;
  input.setAttribute('aria-label', label);
  input.checked = checked;
  input.onchange = () => action(input.checked);
  return input;
}

function range(label, value, min, max, update) {
  const input = element('input');
  input.type = 'range';
  input.setAttribute('aria-label', label);
  input.min = min;
  input.max = max;
  input.value = value;
  input.oninput = () => update(input.valueAsNumber);
  return input;
}

function slider(obj, key, label, min, max, unit, edit, commit) {
  const box = element('label', 'slider');
  const title = element('span', 'slider-caption', label);
  const value = element('output');
  const input = range(label, obj[key], min, max, n => {
    obj[key] = n;
    refresh(n);
    edit?.();
  });
  function refresh(n) {
    value.textContent = key === 'confirmationMs' ? (n / 1000).toFixed(1) + ' s'
      : key === 'thresholdDb' && n === -80 && 'min' in obj ? 'Off' : n + unit;
    input.setAttribute('aria-valuetext', value.textContent);
    input.style.setProperty('--pct', 100 * (n - min) / (max - min) + '%');
  }
  input.onchange = commit ?? null;
  input.setReading = n => { input.value = n; refresh(n); };
  refresh(obj[key]);
  title.append(value);
  box.append(title, input);
  return box;
}

function nameBlock(source) {
  const block = element('div', 'name');
  const heading = element('strong', '', appName(source));
  heading.title = source.name;
  const sub = element('small');
  block.append(heading, sub);
  return {block, sub};
}

function avatar(source) {
  const box = element('span', 'avatar');
  box.dataset.type = sourceIcon(source);
  if (source.id.startsWith('app:')) box.dataset.app = source.id;
  box.append(icon(box.dataset.type));
  window.cduckPanel?.setIcon(box);
  return box;
}

function empty(title, help) {
  const box = element('div', 'empty');
  box.append(element('strong', '', title), element('p', '', help));
  return box;
}

// Undo applies only until the next settings edit. The source could then be
// a target, an exclusion or a trigger in a different profile.
function clearTriggerUndo() {
  $('triggerUndo').hidden = true;
  $('undoRemoval').onclick = null;
}

function removeTrigger(item) {
  const list = profile().triggers;
  const index = list.indexOf(item);
  if (index < 0) return;
  list.splice(index, 1);
  save();

  $('triggerUndo').hidden = false;
  $('removedTrigger').textContent = 'Removed ' + appName(item);
  $('removedTrigger').title = item.name;
  $('undoRemoval').onclick = () => {
    list.splice(index, 0, item);
    save();
    triggerRows[index].box.querySelector('.switch').focus();
  };
  $('undoRemoval').focus();
}

function triggerRow(t) {
  const box = element('div', 'source');
  const row = element('div', 'row');
  const {block, sub} = nameBlock(t);
  const level = element('span', 'level');
  const enabled = toggle('Enable trigger ' + t.name, t.enabled, on => {
    t.enabled = on;
    box.classList.toggle('off', !on);
    save(false);
  });
  row.append(avatar(t), block, enabled,
    tool('Edit ' + t.name, 'tune', () => editTrigger(t)),
    tool('Remove trigger ' + t.name, 'delete', () => removeTrigger(t)));
  const bar = element('div', 'meter');
  const label = element('div', 'meter-caption');
  const reading = element('span', '', 'Level');
  const threshold = element('span', '', 'Threshold');
  const output = element('output');
  const input = range('Threshold for ' + t.name, t.thresholdDb, -80, 0, n => {
    t.thresholdDb = n;
    output.textContent = n + ' dB';
    input.setAttribute('aria-valuetext', output.textContent);
  });
  input.title = 'Drag to set the trigger threshold';
  input.oninput();
  input.onchange = () => save(false);
  bar.append(input);
  reading.append(level);
  threshold.append(output);
  label.append(reading, threshold);
  box.append(row, bar, label);
  const stateFor = t.id.startsWith('input:') ? micState
    : t.id.startsWith('app:') && t.isolateApp ? isolatedAppState : null;
  const warning = stateFor && element('small', 'trigger-warning');
  if (warning) box.append(warning);
  box.classList.toggle('off', !t.enabled);
  $('triggerList').append(box);
  return {box, bar, level, sub, stateFor, warning, item: t};
}

function upsertTarget(item) {
  const list = profile().targets;
  const index = list.findIndex(s => s.id === item.id);
  if (index === -1) list.push(item);
  else list[index] = item;
}

function targetRow(t) {
  const box = element('div', 'row target');
  const {block, sub} = nameBlock(t);
  const bar = element('div', 'mini');
  bar.title = 'Current peak level';
  const level = element('span', 'level');
  level.title = 'Highest active Windows mixer volume, or the highest idle volume when paused';
  const enabled = toggle('Duck ' + t.name, t.enabled, on => {
    t.enabled = on;
    upsertTarget(t);
    box.classList.toggle('off', !on);
    save(false);
  });
  box.classList.toggle('off', !t.enabled);
  box.append(avatar(t), block, bar, level, enabled, tool('Edit ' + t.name, 'tune', () => editTarget(t)));
  $('targetList').append(box);
  return {box, bar, level, sub, item: t};
}

function refreshTargets() {
  const p = profile();
  const ids = [...sources.keys()].filter(id => !id.startsWith('input:')).sort();
  const key = JSON.stringify(ids);
  if (key === targetKey) return;
  targetKey = key;
  const list = new Map(p.targets.map(t => [t.id, t]));
  if (p.mode === 'all') {
    for (const id of ids) {
      if (!list.has(id)) list.set(id, target(sources.get(id)));
    }
  }
  for (const item of [...p.exclusions, ...p.triggers]) list.delete(item.id);
  $('targetList').replaceChildren();
  targetRows = Array.from(list.values(), targetRow);
  if (!targetRows.length) {
    $('targetList').append(p.mode === 'all'
      ? empty('Waiting for playback', 'New apps appear automatically when they play audio.')
      : empty('No targets selected', 'Use Add target to choose the apps to lower.'));
  }
}

// Return an explicit state when a numeric reading would be misleading.
function micState(item, src, warning) {
  const paused = item.directInput && (!item.enabled || !frame.enabled);
  const failed = !paused && src?.inputStatus === 'error';
  warning.hidden = !failed;
  if (paused) {
    return {text: item.enabled ? 'Paused' : 'Off', title: 'Direct mic metering needs both Ducking and this trigger on.'};
  }
  if (!src) return {text: 'Offline', title: 'Check the connection or edit the trigger to choose another mic.'};
  if (failed) {
    const error = src.inputError || 'Cannot read this microphone. Check Windows microphone access.';
    if (warning.textContent !== error) warning.textContent = error;
    return {text: 'Cannot read', title: error};
  }
  if (src.muted) return {text: 'Muted', title: 'Windows reports this microphone is muted.'};
  if (src.inputStatus === 'starting' || (item.directInput && !src.inputStatus)) {
    return {text: 'Starting…', title: 'Waiting for the first direct microphone level.'};
  }
  if (!src.inputStatus && (src.peakDb == null || src.peakDb <= -80)) {
    const missing = src.peakDb == null;
    const reason = missing ? 'Windows has no level for this mic.' : 'Windows reports silence.';
    return {text: missing ? 'N/A' : 'Silent',
      title: reason + ' If this persists while speaking, edit the trigger and try Direct mic metering.'};
  }
}

function isolatedAppState(item, src, warning) {
  const paused = !item.enabled || !frame.enabled;
  const failed = src?.appStatus === 'error';
  // Some app processes can still provide levels when another one fails.
  const error = src?.appError || (failed ? 'Cannot isolate this app. Check Windows compatibility.' : '');
  warning.hidden = paused || !error;
  if (warning.textContent !== error) warning.textContent = error;
  if (paused) {
    return {text: item.enabled ? 'Paused' : 'Off', title: 'Audio isolation needs both Ducking and this trigger on.'};
  }
  if (!src) return {text: 'Offline', title: 'Waiting for the app to open an audio session.'};
  if (failed) return {text: 'Cannot read', title: error};
  if (src.appStatus !== 'live') return {text: 'Starting…', title: 'Waiting for isolated app audio.'};
}

function updateMeters(rows, isTrigger) {
  for (const {box, sub, bar, level, item, stateFor, warning} of rows) {
    const src = sources.get(item.id);
    const present = src && src.count > 0;
    const state = stateFor?.(item, present ? src : null, warning);
    const db = state ? null : src?.peakDb;
    const loud = Number.isFinite(db) && db > -80;
    const adjusted = loud ? db + (item.gainDb ?? 0) : -80;
    bar.style.setProperty('--level', Math.max(0, Math.min(1, (80 + adjusted) / 80)));
    const status = !present ? 'Waiting for source'
      : item.id === defaultMic.id ? src.name
      : src.kind === 'input' ? 'Microphone'
      : src.count + (src.count > 1 ? ' sessions' : ' session') + (src.active === false ? ' · Idle' : '');
    let note = status;
    if (isTrigger) {
      const active = item.enabled && !state && frame.firing.includes(item.id);
      box.classList.toggle('firing', active);
      if (active) note = item.id === defaultMic.id ? 'Triggered · ' + status : 'Triggered';
      if (src?.inputStatus === 'live' && frame.enabled) note = 'Direct · ' + note;
      if (item.isolateApp && !state && src?.appStatus === 'live') note = 'Isolated · ' + note;
      if (item.reduction !== null) note += ' · ' + item.reduction + '% reduction';
      const reading = !present ? 'Offline' : db == null ? 'N/A' : loud ? Math.round(adjusted) + ' dB' : 'Silent';
      level.textContent = state?.text ?? reading;
      level.title = state?.title ?? 'Peak with detection gain, before smoothing';
    } else {
      level.textContent = present && Number.isFinite(src.volume) ? Math.round(src.volume) + '%' : '—';
      if (item.min > 0 || item.max < 100) note += ' · ' + item.min + '–' + item.max + '%';
      if (item.thresholdDb > -80) note += ' · gate ' + item.thresholdDb + ' dB';
    }
    sub.textContent = item.enabled ? note : 'Disabled';
    sub.title = sub.textContent;
  }
}

function updateFrame() {
  if (!settings) return;
  refreshTargets();
  updateMeters(triggerRows, true);
  updateMeters(targetRows, false);
  const held = !!(profile().pushToTalk && frame.enabled && frame.pushToTalkHeld);
  $('pushToTalk').classList.toggle('firing', held);
  $('talkHeld').hidden = !held;
  $('enable').checked = frame.enabled;
  $('test').disabled = !!frame.testing;
  $('test').querySelector('span').textContent = frame.testing ? 'Previewing…' : 'Preview for 2s';
  const busy = frame.testing || frame.ducking;
  document.body.classList.toggle('ducking', !!busy);
  $('lamp').className = busy ? 'busy' : frame.enabled ? 'on' : '';
  $('status').textContent = frame.testing ? 'Previewing' : frame.ducking ? 'Ducking'
    : frame.enabled ? 'Listening' : 'Ducking off';
  const hasTarget = targetRows.some(({item}) => item.enabled && sources.has(item.id));
  $('detail').textContent = busy && !hasTarget ? 'No connected targets'
    : busy ? Math.round(frame.reduction) + '% reduction'
    : frame.enabled ? 'Waiting for a trigger' : 'Live meters only';
  $('message').hidden = !frame.error;
  $('message').textContent = frame.error || '';
}

function drawCurve() {
  const p = profile();
  const sum = p.attackMs + p.holdMs + p.releaseMs;
  const start = sum ? 22 : 160;
  const end = 320 - start;
  const a = start + (end - start) * p.attackMs / (sum || 1);
  const b = a + (end - start) * p.holdMs / (sum || 1);
  const low = 7 + .76 * p.reduction;
  function segment(start, from, end, to) {
    if (p.curve === 'linear') return ' L' + end + ' ' + to;
    // Equal spacing in time reproduces the mixer's smoothstep and cubic ease-out.
    const third = (end - start) / 3;
    const first = p.curve === 'fast' ? to : from;
    return ' C' + (start + third) + ' ' + first + ' ' + (end - third) + ' ' + to + ' ' + end + ' ' + to;
  }
  const line = 'M0 7 H' + start + segment(start, 7, a, low) + ' H' + b + segment(b, low, end, 7) + ' H320';
  $('guides').setAttribute('d', 'M' + a + ' 0V90 M' + b + ' 0V90');
  $('line').setAttribute('d', line);
  $('area').setAttribute('d', line + ' V90H0Z');
  $('remaining').textContent = (100 - p.reduction) + '% volume';
  $('curveName').textContent = ({linear: 'Linear', fast: 'Fast', smooth: 'Smooth'})[p.curve] + ' fade';
}

function applyAppearance() {
  const current = appearanceDraft || settings;
  document.body.classList.toggle('light', !!current.lightTheme);
  document.body.dataset.accent = current.accent || 'gold';
}

function render() {
  const p = profile();
  applyAppearance();
  $('profileName').textContent = p.name;
  $('talkKey').textContent = p.pushToTalk ? shortcutName(p.pushToTalk) : 'Set key';
  $('pushToTalk').classList.toggle('bound', !!p.pushToTalk);
  $('all').setAttribute('aria-pressed', p.mode === 'all');
  $('selected').setAttribute('aria-pressed', p.mode === 'selected');
  $('exclusions').querySelector('span').textContent = 'Exclusions (' + p.exclusions.length + ')';
  $('triggerList').replaceChildren();
  triggerRows = p.triggers.map(triggerRow);
  if (!triggerRows.length) $('triggerList').append(empty('No audio triggers',
    p.pushToTalk ? 'Hold your push-to-talk key to lower audio.' : 'Set a key or add a microphone or a chat app.'));
  targetKey = null;
  const timing = (key, label, max, unit = ' ms') => slider(p, key, label, 0, max, unit, drawCurve, () => save(false));
  $('timings').replaceChildren(timing('reduction', 'Reduction', 100, '%'), timing('attackMs', 'Fade down', 2000),
    timing('holdMs', 'Hold', 5000), timing('releaseMs', 'Fade back', 5000));
  drawCurve();
  updateFrame();
}

// Dialogs edit copies. Cancelling a dialog never changes a stored profile.
const close = () => $('popup').close();
const apply = () => { close(); save(); };
const action = (text, callback) => button(text, callback, 'primary');
const cancel = () => button('Cancel', close);
const remove = callback => button('Remove', callback, 'danger', 'delete');
const help = text => element('p', '', text);
function message(text) {
  $('error').textContent = text;
  $('error').hidden = !text;
}
function dialog(title, content, actions = []) {
  message('');
  $('heading').textContent = title;
  $('heading').title = title;
  $('content').replaceChildren(...content);
  $('content').scrollTop = 0;
  $('actions').replaceChildren(...actions);
  if (!$('popup').open) $('popup').showModal();
}

function setting(name, checked, change, note, disabled = false) {
  const line = element('label', 'setting');
  const copy = element('span', '', name);
  if (note) copy.append(element('small', '', note));
  const input = toggle(name, checked, change);
  input.disabled = disabled;
  line.append(copy, input);
  return line;
}

// WebView2 uses Windows virtual-key numbers. Store the same codes the audio
// worker checks, including the side when a modifier is used on its own.
const keyNames = {
  4: 'Middle mouse', 5: 'Mouse 4', 6: 'Mouse 5', 8: 'Backspace', 9: 'Tab', 13: 'Enter',
  19: 'Pause', 20: 'Caps Lock', 32: 'Space', 33: 'Page Up', 34: 'Page Down', 35: 'End',
  36: 'Home', 37: 'Left', 38: 'Up', 39: 'Right', 40: 'Down', 44: 'Print Screen', 45: 'Insert',
  46: 'Delete', 93: 'Menu', 106: 'Num *', 107: 'Num +', 108: 'Num separator', 109: 'Num −',
  110: 'Num .', 111: 'Num /', 144: 'Num Lock', 145: 'Scroll Lock', 160: 'Left Shift',
  161: 'Right Shift', 162: 'Left Ctrl', 163: 'Right Ctrl', 164: 'Left Alt', 165: 'Right Alt',
  186: ';', 187: '=', 188: ',', 189: '−', 190: '.', 191: '/', 192: 'Grave', 219: '[',
  220: '\\', 221: ']', 222: "'", 226: 'OEM 102'
};
function keyName(key) {
  if ((key >= 48 && key <= 57) || (key >= 65 && key <= 90)) return String.fromCharCode(key);
  if (key >= 96 && key <= 105) return 'Num ' + (key - 96);
  if (key >= 112 && key <= 135) return 'F' + (key - 111);
  return keyNames[key];
}
function shortcutName({key, ctrl, shift, alt}) {
  return [ctrl && 'Ctrl', shift && 'Shift', alt && 'Alt', keyName(key)].filter(Boolean).join(' + ');
}
function virtualKey(event) {
  const code = event.keyCode;
  if (code >= 16 && code <= 18) return 160 + (code - 16) * 2 + Number(event.location === 2);
  return code;
}

const defaultToggleKey = {key: 68, ctrl: true, shift: true, alt: false};

function sameShortcut(a, b) {
  return a && b && a.key === b.key && a.ctrl === b.ctrl && a.alt === b.alt && a.shift === b.shift;
}

function keyPicker(name, value, change, validate, update) {
  let listening = false;
  let pending;
  const row = element('div', 'key-binding');
  const label = element('output');
  label.setAttribute('aria-label', name);
  const record = button('', () => capture(!listening));
  row.append(label, record);

  function refresh() {
    const draft = value();
    label.textContent = listening ? (pending ? shortcutName(pending) : 'Press a key…')
      : draft ? shortcutName(draft) : 'No key assigned';
    record.textContent = listening ? 'Stop listening' : draft ? 'Change key' : 'Set key';
    record.classList.toggle('listening', listening);
    update(listening);
  }
  function stop() { capture(false); }
  function capture(active) {
    if (listening === active) return;
    listening = active;
    pending = null;
    send('capture', {active});
    if (active) {
      message('');
      record.focus();
      window.addEventListener('blur', stop);
      $('popup').addEventListener('close', stop);
    } else {
      window.removeEventListener('blur', stop);
      $('popup').removeEventListener('close', stop);
    }
    refresh();
  }
  function choose(binding) {
    stop();
    const error = validate(binding);
    message(error || '');
    if (error) return;
    change(binding);
    refresh();
  }
  // Only the focused assignment button handles keys. Wait for release so
  // a leading modifier can become either a single key or part of a chord.
  record.onblur = stop;
  record.onkeydown = event => {
    if (!listening) return;
    event.preventDefault();
    if (event.repeat) return;
    const key = virtualKey(event);
    if (key === 27) return stop();
    if (event.metaKey || !keyName(key)) {
      stop();
      return message('Choose a different key. Windows shortcuts are unavailable.');
    }
    if (pending && (pending.key < 160 || pending.key > 165)) return;
    const modifier = key >= 160 && key <= 165;
    pending = {key, ctrl: !modifier && event.ctrlKey, shift: !modifier && event.shiftKey,
      alt: !modifier && event.altKey};
    refresh();
  };
  record.onkeyup = event => {
    if (!listening || pending?.key !== virtualKey(event)) return;
    event.preventDefault();
    choose(pending);
  };
  refresh();
  return {row, choose};
}

function editPushToTalk() {
  const p = profile();
  let draft = p.pushToTalk;
  const mouse = element('div', 'mouse-keys');
  const mouseKeys = [4, 5, 6];
  for (const key of mouseKeys) {
    mouse.append(button(keyName(key), () => picker.choose({key, ctrl: false, shift: false, alt: false})));
  }
  const clear = button('Clear', () => picker.choose(null), 'danger');
  const commit = action('Save', () => { p.pushToTalk = draft; apply(); });

  function validate(next) {
    if (settings.hotkey !== false && sameShortcut(next, settings.toggleKey || defaultToggleKey)) {
      return shortcutName(next) + ' toggles ducking. Choose a different key.';
    }
  }
  const picker = keyPicker('Push-to-talk key', () => draft, binding => { draft = binding; }, validate, listening => {
    mouseKeys.forEach((key, i) => mouse.children[i].setAttribute('aria-pressed', draft?.key === key));
    clear.disabled = !draft;
    commit.disabled = listening || draft === p.pushToTalk;
  });
  dialog('Push to talk', [
    help('With Ducking on, hold your chat app’s push-to-talk key to lower other apps. Releasing it uses the usual hold and fade back.'),
    picker.row,
    help('Press a single key or a combination with Ctrl, Shift or Alt. Esc cancels key assignment.'),
    mouse,
    help('To use only the key for your own voice, switch off the microphone trigger. Leave Discord on to duck when others speak.')
  ], [clear, cancel(), commit]);
}

function micLabel(id, name) {
  if (id !== defaultMic.id) return name;
  const device = sources.get(id)?.name;
  return device ? defaultMic.name + ' · ' + device : defaultMic.name;
}

function micSettings(t, p) {
  const field = element('label', 'field mic-device', 'Microphone');
  const select = element('select');
  const devices = new Map([[defaultMic.id, defaultMic.name]]);
  for (const {id, name} of sources.values()) {
    if (id.startsWith('input:') && id !== defaultMic.id) devices.set(id, name);
  }
  // Keep a saved microphone selectable even while it's unplugged.
  if (!devices.has(t.id)) devices.set(t.id, t.name);
  for (const [id, name] of devices) {
    const used = id !== t.id && find(p.triggers, id);
    const suffix = used ? ' · Already a trigger' : !sources.has(id) ? ' · Offline' : '';
    const option = new Option(micLabel(id, name) + suffix, id);
    option.disabled = !!used;
    select.add(option);
  }
  select.value = t.id;
  select.title = micLabel(t.id, t.name);
  select.onchange = () => {
    t.id = select.value;
    t.name = devices.get(t.id);
    select.title = micLabel(t.id, t.name);
  };
  field.append(select);
  return [field, setting('Direct mic metering', !!t.directInput, on => { t.directInput = on; },
    'Try this if the meter stays Silent or N/A. While this trigger and Ducking are on, cDuck opens this mic in shared mode, '
    + 'measures audio locally and discards it. Windows may show a mic indicator.')];
}

function editTrigger(item) {
  const t = {...item};
  const p = profile();
  const mic = t.id.startsWith('input:');
  const override = { reduction: t.reduction ?? p.reduction };
  const reduction = slider(override, 'reduction', 'Reduction', 0, 100, '%');
  const input = reduction.querySelector('input');
  input.disabled = t.reduction === null;
  const options = mic ? micSettings(t, p) : [];
  if (t.id.startsWith('app:')) {
    options.push(setting('Isolate app audio', !!t.isolateApp, on => { t.isolateApp = on; },
      'Helps keep game sounds out of the chat meter. cDuck measures playback from this app and its child processes '
      + 'locally, then discards the audio. Requires Windows 11 or a compatible build.'));
  }
  dialog(mic ? 'Microphone trigger' : 'Trigger · ' + appName(t), [
    ...options,
    slider(t, 'thresholdDb', 'Threshold', -80, 0, ' dB'),
    slider(t, 'gainDb', 'Detection gain', -20, 20, ' dB'),
    slider(t, 'smoothingMs', 'Smoothing', 0, 500, ' ms'),
    help('Gain changes detection sensitivity only. Increase smoothing to ignore short peaks.'),
    setting('Custom reduction', !input.disabled, on => { input.disabled = !on; },
      'Otherwise use the profile reduction of ' + p.reduction + '%.'),
    reduction
  ], [
    remove(() => { close(); removeTrigger(item); }),
    cancel(), action('Save', () => {
      if (p.triggers.some(other => other !== item && other.id === t.id)) {
        return message('This device is already a trigger.');
      }
      t.reduction = input.disabled ? null : override.reduction;
      Object.assign(item, t);
      apply();
    })
  ]);
}

function editTarget(item) {
  const t = {...item};
  const p = profile();
  const saved = find(p.targets, t.id);
  const actions = [];
  if (saved) {
    actions.push(button(p.mode === 'selected' ? 'Remove' : 'Reset', () => {
      p.targets = p.targets.filter(other => other.id !== t.id);
      apply();
    }, 'danger'));
  }
  actions.push(cancel(), action('Save', () => {
    if (t.min > t.max) return message('Minimum volume cannot exceed maximum volume.');
    upsertTarget(t);
    apply();
  }));
  dialog('Target · ' + appName(t), [
    slider(t, 'min', 'Minimum volume', 0, 100, '%'),
    slider(t, 'max', 'Maximum volume', 0, 100, '%'),
    help('These are Windows mixer limits while ducked. A quiet app will never be turned up.'),
    slider(t, 'thresholdDb', 'Only duck above', -80, 0, ' dB'),
    help('Move this all the way left to disable the target threshold.'),
    button('Add to exclusions', () => {
      p.exclusions.push({id: t.id, name: t.name});
      apply();
    }, '', 'shield')
  ], actions);
}

function chooseSource(role) {
  const p = profile();
  const isTrigger = role === 'trigger';
  const isTarget = role === 'target';
  const candidates = new Map(sources);
  if (isTrigger && !candidates.has(defaultMic.id)) candidates.set(defaultMic.id, defaultMic);
  if (!candidates.has('system')) candidates.set('system', {id: 'system', name: 'System sounds'});
  for (const item of p.targets) if (!candidates.has(item.id)) candidates.set(item.id, item);

  function conflict(id) {
    if (find(p.triggers, id)) return 'Already a trigger';
    if (find(p.exclusions, id)) return 'Excluded';
    if (isTarget && find(p.targets, id)) return 'Already added';
    return '';
  }
  function add({id, name}) {
    if (conflict(id)) return message(conflict(id) + '. Change that selection first.');
    if (isTrigger) {
      p.targets = p.targets.filter(other => other.id !== id);
      p.triggers.push(trigger({id, name: id === defaultMic.id ? defaultMic.name : name}));
    } else if (isTarget) {
      p.targets.push(target({id, name}));
    } else {
      p.exclusions.push({id, name});
    }
    apply();
    if (isTrigger || isTarget) {
      const rows = isTrigger ? triggerRows : targetRows;
      const added = rows.find(row => row.item.id === id);
      added?.box.scrollIntoView({block: 'nearest'});
    }
  }

  const group = element('div', 'picker');
  for (const item of candidates.values()) {
    if (!item.id || (!isTrigger && item.id.startsWith('input:'))) continue;
    const b = button('', () => add(item));
    const label = micLabel(item.id, item.name);
    const reason = conflict(item.id);
    b.disabled = !!reason;
    b.title = label;
    b.append(avatar(item), element('span', '', label),
      element('small', '', reason || (!item.count ? 'Offline' : '')));
    group.append(b);
  }
  const manual = element('form', 'entry');
  const input = element('input');
  input.type = 'text';
  input.placeholder = 'Example.exe';
  input.setAttribute('aria-label', 'Executable name');
  input.maxLength = 255;
  const submit = action('Add', null);
  submit.type = 'submit';
  manual.onsubmit = e => {
    e.preventDefault();
    const name = input.value.trim();
    if (!/^[^\\/:*?"<>|\x00-\x1f]+\.exe$/i.test(name)) {
      return message('Enter just the executable name, including .exe.');
    }
    add({id: 'app:' + name.toLowerCase(), name});
  };
  manual.append(input, submit);
  const copy = isTrigger
    ? 'Triggers never duck. Adding a target here removes its target settings.'
    : isTarget && p.mode === 'all'
      ? 'All eligible apps already duck. Add one to keep its controls visible even when offline.'
      : 'Apps are matched by executable name across restarts.';
  dialog('Add ' + role, [help(copy), group, element('div', 'subhead', 'Add an app by name'), manual]);
}

function exclusions() {
  const p = profile();
  const group = element('div', 'picker');
  for (const item of p.exclusions) {
    const b = button('', () => {
      p.exclusions = p.exclusions.filter(s => s.id !== item.id);
      save();
      exclusions();
    });
    b.title = 'Remove ' + item.name + ' from exclusions';
    b.append(avatar(item), element('span', '', item.name), element('small', '', 'Remove'), icon('minus'));
    group.append(b);
  }
  if (!p.exclusions.length) group.append(help('No exclusions yet.'));
  dialog('Exclusions', [help('These apps keep their volume in both target modes. Triggers are protected automatically.'), group],
    [button('Done', close), action('Add exclusion', () => chooseSource('exclusion'))]);
}

function advanced() {
  const p = profile();
  const values = {...p};
  const field = element('label', 'field', 'Fade curve');
  const curve = element('select');
  for (const key of ['smooth', 'linear', 'fast']) {
    curve.add(new Option(key[0].toUpperCase() + key.slice(1), key));
  }
  curve.value = p.curve;
  field.append(curve);
  dialog('Advanced response', [
    field,
    slider(values, 'confirmMs', 'Trigger delay', 0, 5000, ' ms'),
    help('The trigger must stay above its threshold for this long. A short delay can filter clicks and brief notifications.'),
    help('Fade down sets how quickly apps get quieter. Hold starts after the last trigger goes quiet. Fade back restores volume.')
  ], [cancel(), action('Save', () => {
    p.curve = curve.value;
    p.confirmMs = values.confirmMs;
    apply();
  })]);
}

function toggleProblem(binding) {
  const {key, ctrl, alt} = binding;
  if (key === 123) return 'Windows reserves F12. Choose another key.';
  if (!ctrl && !alt && key !== 19 && key !== 145 && (key < 112 || key > 135)) {
    return 'Use Ctrl or Alt with this key, or choose a function key.';
  }
  const conflict = settings.profiles.find(p => sameShortcut(p.pushToTalk, binding));
  if (conflict) return '“' + conflict.name + '” uses this key for push to talk. Choose a different shortcut.';
}

let outputs = {devices: [], defaultId: ''};
let refreshOutputs;
window.cduckOutputs = state => {
  outputs = state;
  refreshOutputs?.();
};

// Pairing is optional. Each role belongs to an ordinary endpoint rule, so
// manual labels and Windows device names never compete to choose an action.
function outputPair(rules, changed) {
  const box = element('details', 'output-pair');
  const header = element('summary', '', 'Assign speakers and headset');
  const note = help('Choose a device or switch outputs in Windows and click Use current. New rules pause ducking on speakers and enable it on a headset.');
  const notice = element('small', 'pair-notice');
  notice.role = 'status';
  const swap = button('Swap devices', () => {
    const speakers = assigned('speakers');
    const headset = assigned('headset');
    if (!speakers || !headset) return;
    rules.set(headset.id, {...speakers, id: headset.id, name: headset.name});
    rules.set(speakers.id, {...headset, id: speakers.id, name: speakers.name});
    changed();
  }, 'text-button');
  box.append(header, note);
  const assigned = role => [...rules.values()].find(rule => rule.role === role);

  function assign(role, id) {
    const previous = assigned(role);
    const existing = rules.get(id);
    if (previous?.id === id) return;
    if (existing?.role) {
      notice.textContent = 'Choose two different Windows outputs. This one is already assigned.';
      return;
    }
    const name = find(outputs.devices, id)?.name ?? existing?.name;
    if (id && !name) return;
    if (previous) rules.delete(previous.id);
    if (id) {
      // Keep a device's custom action on first assignment. If a role moves,
      // its action and any selected profile move with it.
      const action = previous ?? existing;
      const enabled = action?.enabled ?? (role === 'headset');
      rules.set(id, {id, name, role, enabled, profile: action?.profile ?? null});
    }
    changed();
  }

  const fields = ['Speakers', 'Headset'].map(label => {
    const role = label.toLowerCase();
    const row = element('div', 'pair-field');
    const select = element('select');
    select.setAttribute('aria-label', label + ' output');
    select.onchange = () => {
      assign(role, select.value);
      select.value = assigned(role)?.id || '';
    };
    const use = button('Use current', () => {
      if (outputs.defaultId) assign(role, outputs.defaultId);
    }, 'text-button');
    use.title = 'Use current output as ' + role;
    use.setAttribute('aria-label', use.title);
    row.append(element('strong', '', label), use, select);
    box.append(row);
    return {role, select, use};
  });
  box.append(swap, notice);

  function refresh(labels, online) {
    const current = outputs.defaultId;
    swap.hidden = !assigned('speakers') || !assigned('headset');
    notice.textContent = labels.size === 1
      ? 'Windows lists one output. Switch to another output to assign it separately.'
      : 'Moving or clearing an assignment removes its previous rule when you save.';
    for (const {role, select, use} of fields) {
      const selected = assigned(role)?.id || '';
      const none = element('option', '', 'Not assigned');
      none.value = '';
      select.replaceChildren(none);
      for (const [id, name] of labels) {
        const prefix = !online.has(id) ? 'Offline · ' : id === current ? 'Default · ' : '';
        const option = element('option', '', prefix + name);
        option.value = id;
        option.disabled = !!rules.get(id)?.role && id !== selected;
        select.append(option);
      }
      select.value = selected;
      use.disabled = !online.has(current) || current === selected;
    }
  }
  return {box, refresh};
}

function outputSettings(draft) {
  const section = element('details', 'output-devices');
  const summary = element('summary');
  const current = element('small');
  const count = element('small', 'rule-count');
  const title = element('span', '', 'Output devices');
  title.append(current);
  summary.append(icon('sound'), title, count, icon('down'));
  const automatic = setting('Automatic switching', draft.outputSwitching, on => {
    draft.outputSwitching = on;
    refresh();
  });
  const hint = help('');
  const list = element('div', 'output-list');
  const empty = help('Connect speakers or a headset to add a rule.');
  const rules = new Map((draft.outputRules || []).map(rule => [rule.id, rule]));
  const pair = outputPair(rules, changed);
  const options = element('div', 'output-options');
  options.append(automatic, hint, pair.box);
  const layout = element('div', 'output-layout');
  layout.append(options, list, empty);
  section.append(summary, layout);
  section.ontoggle = () => { if (section.open) summary.scrollIntoView({block: 'start'}); };

  // Keep each control bound to its endpoint while the device list changes.
  // Never change the saved rules until the user accepts Settings.
  const rows = new Map();
  function changed() {
    draft.outputRules = [...rules.values()];
    refresh();
  }
  function updateCount() {
    const state = draft.outputSwitching ? 'On' : 'Off';
    count.textContent = rules.size ? state + ' · ' + rules.size + (rules.size === 1 ? ' rule' : ' rules') : state;
  }
  function makeRow(id, deviceName) {
    const row = element('label', 'output-device');
    const label = element('span');
    const status = element('small');
    const select = element('select');
    function choice(value, name) {
      const option = element('option', '', name);
      option.value = value;
      select.append(option);
    }
    choice('unchanged', 'Leave unchanged');
    choice('pause', 'Pause ducking');
    choice('enable', 'Enable ducking');
    draft.profiles.forEach((p, i) => choice('profile:' + i, 'Enable with ' + p.name));
    select.onchange = () => {
      const action = select.value;
      if (action === 'unchanged') rules.delete(id);
      else {
        const name = find(outputs.devices, id)?.name ?? deviceName;
        const profile = action.startsWith('profile:') ? Number(action.slice(8)) : null;
        rules.set(id, {...rules.get(id), id, name, enabled: action !== 'pause', profile});
      }
      changed();
    };
    row.append(label, status, select);
    list.append(row);
    return {row, label, status, select};
  }
  function refresh() {
    const online = new Map(outputs.devices.map(device => [device.id, device.name]));
    const names = new Map(online);
    for (const rule of rules.values()) if (!online.has(rule.id)) names.set(rule.id, rule.name);
    let summaryText = 'No default output';
    hint.textContent = draft.outputSwitching
      ? 'Set a rule for each Windows output. Saving applies the rule for the current default.'
      : 'Follow the default Windows output. When off, cDuck keeps your profile and ducking state.';
    list.hidden = !draft.outputSwitching || names.size === 0;
    pair.box.hidden = !draft.outputSwitching || names.size === 0;
    empty.hidden = !draft.outputSwitching || online.size > 0;
    for (const [id, view] of rows) {
      if (names.has(id)) continue;
      view.row.remove();
      rows.delete(id);
    }
    const byName = new Map();
    // Number matching names by endpoint ID so a scan in a different order
    // never swaps the displayed numbers or exposes the IDs in the labels.
    for (const id of [...names.keys()].sort()) {
      const name = names.get(id);
      if (!byName.has(name)) byName.set(name, []);
      byName.get(name).push(id);
    }
    const labels = new Map();
    for (const [id, name] of names) {
      if (!rows.has(id)) rows.set(id, makeRow(id, name));
      const {row, label, status, select} = rows.get(id);
      const same = byName.get(name);
      const windowsName = same.length > 1 ? name + ' #' + (same.indexOf(id) + 1) : name;
      labels.set(id, windowsName);
      const rule = rules.get(id);
      select.value = !rule ? 'unchanged' : !rule.enabled ? 'pause'
        : rule.profile == null ? 'enable' : 'profile:' + rule.profile;
      const role = rule?.role === 'speakers' ? 'Speakers' : rule?.role === 'headset' ? 'Headset' : '';
      label.textContent = role ? role + ' · ' + windowsName : windowsName;
      const active = online.has(id) && outputs.defaultId === id;
      if (active) summaryText = 'Default · ' + label.textContent;
      row.classList.toggle('current', active);
      status.textContent = active ? 'Default' : online.has(id) ? '' : 'Offline';
      select.setAttribute('aria-label', label.textContent + (status.textContent ? ' · ' + status.textContent : ''));
    }
    pair.refresh(labels, online);
    current.textContent = current.title = summaryText;
    updateCount();
  }
  refreshOutputs = refresh;
  $('popup').addEventListener('close', () => {
    if (refreshOutputs === refresh) refreshOutputs = null;
  }, {once: true});
  refresh();
  return section;
}

function customCues(draft, player, warnings) {
  const panel = element('div', 'custom-cues');
  let picking;
  for (const enabled of [true, false]) {
    const name = enabled ? 'On' : 'Off';
    const key = enabled ? 'on' : 'off';
    const row = element('div', 'cue-file');
    const play = player.button(enabled);
    const file = element('span', 'copy');
    file.setAttribute('role', 'status');
    const warning = element('small', 'cue-warning');
    warning.id = 'cueWarning-' + key;
    warning.setAttribute('role', 'status');
    const choose = button('', () => {
      player.stop();
      picking = {enabled, update};
      message('');
      send('chooseCue', {enabled});
    }, 'text-button');
    choose.setAttribute('aria-label', 'Choose ' + name + ' sound');
    const reset = tool('Reset ' + name + ' sound to Glass', 'close', () => {
      player.stop();
      message('');
      update(null);
      choose.focus();
    });
    function update(path, problem) {
      draft.customSounds[key] = path;
      file.textContent = file.title = path ? path.split(/[\\/]/).pop() : 'Glass';
      choose.textContent = path ? 'Replace…' : 'Choose…';
      reset.hidden = !path;
      warning.textContent = path && problem ? problem : '';
      warning.hidden = !warning.textContent;
      if (warning.hidden) choose.removeAttribute('aria-describedby');
      else choose.setAttribute('aria-describedby', warning.id);
    }
    update(draft.customSounds[key], warnings?.[key]);
    row.append(play, file, choose, reset, warning);
    panel.append(row);
  }
  panel.append(element('small', '',
    'WAV, MP3 or OGG · Up to 10 seconds and 10 MB. Keep the files in place.'));
  window.cduckCueChosen = ({enabled, path, error}) => {
    if (!picking || picking.enabled !== enabled) return;
    const {update} = picking;
    picking = null;
    if (!$('popup').open || !panel.isConnected || panel.hidden) return;
    if (error) message(error);
    else if (path) update(path);
  };
  return panel;
}

// The host can interrupt a preview with the real shortcut. A previous
// playback result must never clear the newly selected preview.
let previewId = 0;
function cuePlayer(draft, controls) {
  let active, timer;
  function finish() {
    clearTimeout(timer);
    active?.paint(false);
    active = null;
  }
  function stop() {
    if (!active) return;
    finish();
    send('stopCue');
  }
  function previewButton(enabled, description = '') {
    const name = enabled ? 'On' : 'Off';
    const play = button(name + description, () => {
      const repeat = active?.button === play;
      stop();
      if (repeat) return;
      message('');
      active = {button: play, paint, id: ++previewId};
      paint(true);
      send('previewCue', {
        id: active.id, style: draft.soundStyle, enabled, volume: draft.soundVolume,
        path: draft.soundStyle === 'custom' ? draft.customSounds[enabled ? 'on' : 'off'] : null
      });
    }, '', 'play');
    function paint(playing) {
      play.classList.toggle('cue-playing', playing);
      play.title = (playing ? 'Stop ' : 'Preview ') + name + ' sound' + description;
      play.setAttribute('aria-label', play.title);
    }
    paint(false);
    return play;
  }
  window.cduckStopCue = stop;
  window.cduckCueResult = (problem, duration, id) => {
    if (!active || (id != null && id !== active.id)) return;
    if (!$('popup').open || !controls.isConnected) return stop();
    if (problem) message(problem);
    if (problem || !duration) finish();
    else timer = setTimeout(finish, duration);
  };
  return {button: previewButton, stop};
}

function shortcutSettings(draft, commit, warnings) {
  const section = element('div', 'shortcut-settings');
  const controls = element('fieldset', 'shortcut-controls');
  const player = cuePlayer(draft, controls);
  controls.disabled = !draft.hotkey;
  const title = element('div', 'settings-title');
  title.append(icon('keyboard'), setting('Toggle ducking shortcut', draft.hotkey, on => {
    player.stop();
    draft.hotkey = on;
    controls.disabled = !on;
    message('');
  }));
  section.append(title, controls);
  const reset = button('Reset', () => picker.choose(defaultToggleKey), 'text-button');
  reset.title = 'Reset to ' + shortcutName(defaultToggleKey);
  const picker = keyPicker('Ducking shortcut', () => draft.toggleKey, key => {
    draft.toggleKey = key;
  }, toggleProblem, listening => {
    if (listening) player.stop();
    reset.disabled = listening || sameShortcut(draft.toggleKey, defaultToggleKey);
    commit.disabled = listening;
  });
  picker.row.append(reset);
  const style = element('label', 'field sound-style', 'Sound style');
  const sounds = element('select');
  sounds.setAttribute('aria-label', 'Sound style');
  for (const name of ['Glass', 'Spark', 'Switch', 'Drop', 'Original', 'Custom']) {
    const option = element('option', '', name === 'Glass' ? 'Glass (default)' : name);
    option.value = name.toLowerCase();
    sounds.append(option);
  }
  sounds.value = draft.soundStyle;
  style.append(sounds);
  const volume = slider(draft, 'soundVolume', 'Sound volume', 0, 100, '%', player.stop);
  volume.classList.add('cue-volume');
  const previews = element('div', 'cue-preview');
  previews.append(
    player.button(true, ' · rising'),
    player.button(false, ' · double')
  );
  const files = customCues(draft, player, warnings);
  function showStyle() {
    previews.hidden = sounds.value === 'custom';
    files.hidden = !previews.hidden;
  }
  sounds.onchange = () => {
    player.stop();
    draft.soundStyle = sounds.value;
    message('');
    showStyle();
    if (!files.hidden) files.scrollIntoView({block: 'nearest'});
  };
  showStyle();
  controls.append(picker.row,
    element('small', '', 'Use Ctrl or Alt with a key, or a function key. Esc cancels.'),
    setting('Shortcut sounds', draft.toggleSounds, on => {
      player.stop();
      draft.toggleSounds = on;
    }, 'Play a sound when you use the shortcut.'),
    style, volume, previews, files);
  return section;
}

function accentPicker(draft) {
  const row = element('div', 'setting accent-picker', 'Accent color');
  const swatches = element('div', 'swatches');
  swatches.setAttribute('role', 'radiogroup');
  swatches.setAttribute('aria-label', 'Accent color');
  for (const name of ['Gold', 'Mint', 'Blue', 'Violet', 'Rose']) {
    const choice = element('input');
    choice.type = 'radio';
    choice.name = 'accent';
    choice.value = choice.dataset.accent = name.toLowerCase();
    choice.checked = choice.value === draft.accent;
    choice.title = name;
    choice.setAttribute('aria-label', name);
    choice.onchange = () => {
      draft.accent = choice.value;
      applyAppearance();
    };
    swatches.append(choice);
  }
  row.append(swatches);
  return row;
}

function preferences({enabled, moved, temporary, error, warnings = {}}) {
  if ($('popup').open) return;
  const draft = {
    hotkey: true, toggleKey: defaultToggleKey, toggleSounds: true, soundStyle: 'glass', soundVolume: 100,
    outputSwitching: false, accent: 'gold', showIndicator: false, ...settings,
    indicator: {...indicatorDefaults, ...settings.indicator},
    indicatorEvents: {...indicatorEventDefaults, ...settings.indicatorEvents},
    customSounds: {on: null, off: null, ...settings.customSounds}
  };
  // Preview both appearance controls without writing to the saved profile.
  // A device switch can redraw the window while Preferences is still open.
  appearanceDraft = draft;
  $('popup').addEventListener('close', () => {
    if (appearanceDraft !== draft) return;
    appearanceDraft = null;
    window.cduckStopCue?.();
    send('discardCueDraft');
    applyAppearance();
  }, {once: true});
  let startup = enabled;
  let note = moved ? 'Another copy starts at sign-in. Save to use this copy instead.'
    : 'Open cDuck when you sign in to Windows.';
  if (temporary) note += ' Extract the ZIP to a permanent folder before enabling startup.';
  const option = (key, title, help) => setting(title, draft[key], on => { draft[key] = on; }, help);
  const updates = element('label', 'update-choice');
  const updateLabel = element('span', '', 'Software updates');
  updateLabel.append(element('small', '', 'Automatic checks contact GitHub after launch and daily. You choose when to install.'));
  const mode = element('select');
  mode.setAttribute('aria-label', 'Software updates');
  for (const [value, label] of [['manual', 'Manual only'], ['check', 'Check automatically'], ['download', 'Check and download']]) {
    const choice = element('option', '', label);
    choice.value = value;
    mode.append(choice);
  }
  mode.value = draft.updates || 'check';
  mode.onchange = () => { draft.updates = mode.value; };
  updates.append(icon('update'), updateLabel, mode);
  const commit = action('Save', () => {
    const problem = draft.hotkey && toggleProblem(draft.toggleKey);
    if (problem) return message(problem);
    const update = !error && (startup !== enabled || (moved && startup));
    commit.disabled = true;
    // A device switch may have activated a profile while this draft was open.
    draft.active = settings.active;
    send('save', {settings: draft, preferences: true, startWithWindows: update ? startup : undefined});
  });
  // Windows can reject a shortcut already owned by another application.
  // Keep the draft open for corrections until the desktop confirms the save.
  window.cduckPreferenceSaved = problem => {
    if (!$('popup').open || !commit.isConnected) return;
    commit.disabled = false;
    if (problem) return message(problem);
    close();
  };
  const general = element('div', 'window-settings');
  const title = element('h3', 'settings-title');
  title.append(icon('app'), document.createTextNode('Window and startup'));
  const start = setting('Start with Windows', startup, on => { startup = on; }, error || note, !!error);
  if (!error && !moved && !temporary) start.classList.add('optional-hint');
  const minimized = option('startMinimized', 'Start minimized', 'Open directly in the system tray.');
  minimized.classList.add('optional-hint');
  const indicator = element('div', 'setting indicator-option');
  const enabledIndicator = toggle('Show on-screen ducking indicator', draft.showIndicator, on => {
    draft.showIndicator = on;
  });
  const customize = button('Customize', () => {
    window.cduckStopCue?.();
    const scroll = $('content').scrollTop;
    editIndicator(draft, commit, () => {
      enabledIndicator.checked = draft.showIndicator;
      showSettings();
      $('content').scrollTop = scroll;
      customize.focus({preventScroll: true});
    });
  }, 'text-button');
  customize.title = 'Customize the on-screen indicator';
  const label = element('label', '', 'On-screen indicator');
  enabledIndicator.id = label.htmlFor = 'showIndicator';
  indicator.append(label, customize, enabledIndicator);
  general.append(title,
    start, minimized,
    option('closeToTray', 'Close to system tray'),
    option('minimizeToTray', 'Minimize to system tray'),
    indicator,
    setting('Light theme', draft.lightTheme, on => { draft.lightTheme = on; applyAppearance(); }),
    accentPicker(draft));
  const grid = element('div', 'preferences');
  grid.append(general, shortcutSettings(draft, commit, warnings), updates, outputSettings(draft));
  const about = button('About cDuck', () => {
    window.cduckStopCue?.();
    const scroll = $('content').scrollTop;
    showAbout(() => {
      showSettings();
      $('content').scrollTop = scroll;
      about.focus({preventScroll: true});
    });
  }, 'text-button');
  function showSettings() {
    dialog('Settings', [grid], [
      button('Quit cDuck', () => send('quit'), 'danger'),
      about,
      cancel(),
      commit
    ]);
  }
  showSettings();
}

function editProfile(mode) {
  const current = profile();
  const field = element('label', 'field', 'Name');
  const input = element('input');
  input.type = 'text';
  input.maxLength = 48;
  input.placeholder = 'Profile name';
  input.value = mode === 'Rename' ? current.name : mode === 'Duplicate' ? (current.name + ' copy').slice(0, 48) : '';
  field.append(input);
  function submit() {
    const name = input.value.trim();
    if (!name) return message('Enter a profile name.');
    if (settings.profiles.some(p => p.name.toLowerCase() === name.toLowerCase() && (p !== current || mode !== 'Rename'))) {
      return message('This profile name is already in use.');
    }
    if (mode === 'Rename') current.name = name;
    else {
      const entry = mode === 'Duplicate' ? {...structuredClone(current), name} : blankProfile(name);
      settings.active = settings.profiles.push(entry) - 1;
    }
    apply();
  }
  input.onkeydown = event => { if (event.key === 'Enter') { event.preventDefault(); submit(); } };
  dialog(mode + ' profile', [field], [button('Back', profiles), action('Save', submit)]);
  input.focus();
  input.select();
}

function profiles() {
  const group = element('div', 'picker');
  for (const [index, entry] of settings.profiles.entries()) {
    const active = settings.active === index;
    const b = button('', () => { settings.active = index; apply(); }, active ? 'on' : '');
    b.title = entry.name;
    b.append(icon('layers'), element('span', '', entry.name));
    if (active) b.append(icon('check'));
    group.append(b);
  }
  const create = action('New profile', () => editProfile('New'));
  const duplicate = button('Duplicate', () => editProfile('Duplicate'));
  create.disabled = duplicate.disabled = settings.profiles.length >= 32;
  const del = button('Delete', () => {
    const index = settings.active;
    const rules = settings.outputRules || [];
    const affected = rules.filter(rule => rule.profile === index).length;
    const notes = [help('Remove “' + profile().name + '” and its settings?')];
    if (affected) notes.push(help('This also removes ' + affected
      + (affected === 1 ? ' output device rule.' : ' output device rules.')));
    dialog('Delete profile?', notes, [
      button('Cancel', profiles), button('Delete', () => {
        settings.outputRules = rules.filter(rule => rule.profile !== index)
          .map(rule => rule.profile > index ? {...rule, profile: rule.profile - 1} : rule);
        settings.profiles.splice(index, 1);
        settings.active = Math.min(index, settings.profiles.length - 1);
        apply();
      }, 'danger')
    ]);
  }, 'danger');
  del.disabled = settings.profiles.length < 2;
  dialog('Profiles', [group, window.cduckPanel.transfers()],
    [del, button('Rename', () => editProfile('Rename')), duplicate, create]);
}

// The host uses its own release metadata. Buttons send only the selected
// operation, never file paths, shell commands or addresses.
let installedVersion;
function showUpdate({state, current, version, error}) {
  installedVersion = current;
  const offer = Boolean(version);
  const busy = state === 'checking' || state === 'downloading';
  const states = {
    idle: ['Check for a new version', 'Look for the latest stable Windows build on GitHub.', 'Check now', 'checkUpdates'],
    checking: ['Checking GitHub…', 'You can close this window and keep using cDuck.', 'Checking…'],
    current: ['You’re up to date', 'You have the latest stable release or a newer build.', 'Check again', 'checkUpdates'],
    available: ['cDuck v' + version + ' is available', 'Download the Windows update and verify its SHA-256 checksum. cDuck will wait for you to restart.', 'Download update', 'downloadUpdate'],
    downloading: ['Downloading v' + version + '…', 'Audio controls stay active. You can close this window while cDuck downloads and verifies the update.', 'Downloading…'],
    ready: ['Ready to install v' + version, 'cDuck will restore your app volumes and restart. Your profiles stay in place, and cDuck keeps a backup of the previous version.', 'Install and restart', 'installUpdate'],
    failed: ['Update unsuccessful', error || 'Check your connection or download the release manually.', 'Check again', 'checkUpdates']
  };
  const [title, info, label, command] = states[state] || states.failed;
  $('updateLabel').textContent = state === 'ready' ? 'Restart to update' : offer ? 'Update v' + version : 'Updates';
  $('updateOpen').classList.toggle('offer', offer);
  $('updateOpen').classList.toggle('busy', busy);
  $('updateSummary').className = offer ? 'offer' : state;
  $('updateVersion').textContent = 'Installed · cDuck v' + current;
  $('updateState').textContent = title;
  $('updateInfo').textContent = info;
  $('updateLater').textContent = offer ? 'Later' : 'Close';
  const action = $('updateAction');
  action.disabled = busy;
  action.textContent = label;
  action.onclick = () => {
    if (!command) return;
    action.disabled = true;
    send(command);
  };
}

function openUpdates() {
  if (!settings || $('updates').open || $('popup').open || $('diagnostics').open || $('recovery').open) return;
  const mode = {
    manual: 'Automatic checks are off.',
    check: 'Automatic checks are on.',
    download: 'Automatic checks and downloads are on.'
  };
  $('updateMode').textContent = (mode[settings.updates] || mode.check) + ' Change this in Settings.';
  $('updates').showModal();
}

window.cduckUpdate = showUpdate;
window.cduckShowUpdates = openUpdates;
$('updateOpen').onclick = openUpdates;
$('updateClose').onclick = $('updateLater').onclick = () => $('updates').close();
$('releasePage').onclick = () => send('releasePage');
$('diagnosticsOpen').onclick = () => window.cduckDiagnostics.open();
$('close').onclick = close;
$('profiles').onclick = profiles;
$('settings').onclick = () => send('preferences');
$('enable').onchange = e => send('enable', { enabled: e.target.checked });
$('tray').onclick = () => send('tray');
$('test').onclick = () => send('test');
$('pushToTalk').onclick = editPushToTalk;
$('triggerAdd').onclick = () => chooseSource('trigger');
$('dismissRemoval').onclick = () => { clearTriggerUndo(); $('triggerAdd').focus(); };
$('targetAdd').onclick = () => chooseSource('target');
$('advanced').onclick = advanced;
$('exclusions').onclick = exclusions;
for (const mode of ['all', 'selected']) {
  $(mode).onclick = () => { profile().mode = mode; save(); };
}

window.cduckPreferences = preferences;
window.cduckOutputProfile = index => {
  if (!settings?.profiles[index] || settings.active === index) return;
  // Profile editors hold references to the old profile. Global settings can stay open.
  if ($('popup').open && !$('content').querySelector('.output-devices, .indicator-editor, .about-view, .news-view, .notice-view')) close();
  clearTriggerUndo();
  settings.active = index;
  render();
};
window.cduckSettings = value => {
  if (settings && JSON.stringify(settings) === JSON.stringify(value)) return;
  if ($('popup').open) close();
  clearTriggerUndo();
  settings = value;
  document.body.inert = false;
  render();
};
window.cduckFrame = value => {
  frame = value;
  window.cduckPanel?.update(value);
  sources = new Map(frame.sources.filter(item => item.id).map(item => [item.id, item]));
  updateFrame();
  if ($('diagnostics').open) window.cduckDiagnostics.update(frame);
};
document.body.inert = true;
if (!window.ipc) $('status').textContent = 'Open cDuck.exe to connect to Windows audio';
