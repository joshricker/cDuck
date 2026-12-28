'use strict';

// The Windows host owns the settings file, audio meters and mixer.
// Only send user actions. Incoming samples update existing DOM nodes in place.
const $ = id => document.getElementById(id);
const defaultMic = { id: 'input:default', name: 'Default communications mic' };
const discord = { id: 'app:discord.exe', name: 'Discord.exe' };
const trigger = ({id, name}) => ({
  id, name, enabled: true, thresholdDb: -38, smoothingMs: 30, gainDb: 0, reduction: null
});
const target = ({id, name}) => ({ id, name, enabled: true, min: 0, max: 100, thresholdDb: -80 });
const blankProfile = name => ({
  name, mode: 'all', triggers: [trigger(discord), trigger(defaultMic)], targets: [], exclusions: [],
  reduction: 60, attackMs: 100, holdMs: 500, releaseMs: 750, confirmMs: 40, curve: 'smooth'
});

let settings;
let frame = { enabled: false, sources: [], firing: [] };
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
  send('save', { settings });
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
    value.textContent = key === 'thresholdDb' && n === -80 && 'min' in obj ? 'Off' : n + unit;
    input.setAttribute('aria-valuetext', value.textContent);
    input.style.setProperty('--pct', 100 * (n - min) / (max - min) + '%');
  }
  input.onchange = commit ?? null;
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
  box.append(icon(box.dataset.type));
  return box;
}

function empty(title, help) {
  const box = element('div', 'empty');
  box.append(element('strong', '', title), element('p', '', help));
  return box;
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
  row.append(avatar(t), block, level, enabled, tool('Edit ' + t.name, 'tune', () => editTrigger(t)));
  const bar = element('div', 'meter');
  const label = element('div', 'meter-caption');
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
  label.append('Threshold', output);
  box.append(row, bar, label);
  box.classList.toggle('off', !t.enabled);
  $('triggerList').append(box);
  return {box, bar, level, sub, item: t};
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

function updateMeters(rows, isTrigger) {
  for (const {box, sub, bar, level, item} of rows) {
    const src = sources.get(item.id);
    const db = src?.peakDb;
    const present = src && src.count > 0;
    const loud = Number.isFinite(db) && db > -80;
    const adjusted = loud ? db + (item.gainDb ?? 0) : -80;
    bar.style.setProperty('--level', Math.max(0, Math.min(1, (80 + adjusted) / 80)));
    const status = !present ? 'Waiting for source'
      : item.id === defaultMic.id ? src.name
      : src.kind === 'input' ? 'Microphone'
      : src.count + (src.count > 1 ? ' sessions' : ' session') + (src.active === false ? ' · Idle' : '');
    let note = status;
    if (isTrigger) {
      const active = item.enabled && frame.firing.includes(item.id);
      box.classList.toggle('firing', active);
      if (active) note = 'Triggered';
      if (item.reduction !== null) note += ' · ' + item.reduction + '% reduction';
      level.textContent = !present ? 'Offline' : db == null ? 'N/A' : loud ? Math.round(adjusted) + ' dB' : 'Silent';
      level.title = 'Peak with detection gain, before smoothing';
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
  $('enable').checked = frame.enabled;
  $('test').disabled = !!frame.testing;
  $('test').querySelector('span').textContent = frame.testing ? 'Testing…' : 'Test for 2s';
  const busy = frame.testing || frame.ducking;
  $('lamp').className = busy ? 'busy' : frame.enabled ? 'on' : '';
  $('status').textContent = frame.testing ? 'Testing' : frame.ducking ? 'Ducking'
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

function render() {
  const p = profile();
  $('profileName').textContent = p.name;
  $('all').setAttribute('aria-pressed', p.mode === 'all');
  $('selected').setAttribute('aria-pressed', p.mode === 'selected');
  $('exclusions').querySelector('span').textContent = 'Exclusions (' + p.exclusions.length + ')';
  $('triggerList').replaceChildren();
  triggerRows = p.triggers.map(triggerRow);
  if (!triggerRows.length) $('triggerList').append(empty('No triggers', 'Add a microphone or a chat app.'));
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

function setting(name, checked, change, note) {
  const line = element('label', 'setting');
  const copy = element('span', '', name);
  if (note) copy.append(element('small', '', note));
  line.append(copy, toggle(name, checked, change));
  return line;
}

function editTrigger(item) {
  const t = {...item};
  const p = profile();
  const override = { reduction: t.reduction ?? p.reduction };
  const reduction = slider(override, 'reduction', 'Reduction', 0, 100, '%');
  const input = reduction.querySelector('input');
  input.disabled = t.reduction === null;
  dialog('Trigger · ' + appName(t), [
    slider(t, 'thresholdDb', 'Threshold', -80, 0, ' dB'),
    slider(t, 'gainDb', 'Detection gain', -20, 20, ' dB'),
    slider(t, 'smoothingMs', 'Smoothing', 0, 500, ' ms'),
    help('Gain changes detection sensitivity only. Increase smoothing to ignore short peaks.'),
    setting('Custom reduction', !input.disabled, on => { input.disabled = !on; },
      'Otherwise use the profile reduction of ' + p.reduction + '%.'),
    reduction
  ], [
    remove(() => { p.triggers = p.triggers.filter(other => other.id !== t.id); apply(); }),
    cancel(), action('Save', () => {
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
    const label = item.id === defaultMic.id ? defaultMic.name : item.name;
    const reason = conflict(item.id);
    b.disabled = !!reason;
    b.title = label;
    b.append(icon(sourceIcon(item)), element('span', '', label),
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
    b.append(icon(sourceIcon(item)), element('span', '', item.name), element('small', '', 'Remove'), icon('minus'));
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

function preferences() {
  const draft = {...settings};
  const option = (key, title, help) => setting(title, draft[key], on => { draft[key] = on; }, help);
  dialog('Settings', [
    option('closeToTray', 'Close to system tray', 'Keep cDuck running when the window closes.'),
    option('minimizeToTray', 'Minimize to system tray'),
    option('startMinimized', 'Start minimized'),
    option('hotkey', 'Global keyboard shortcut', 'Ctrl + Shift + D toggles ducking while cDuck is running.')
  ], [
    button('Quit cDuck', () => send('quit'), 'danger'),
    cancel(),
    action('Save', () => { settings = draft; apply(); })
  ]);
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
    dialog('Delete profile?', [help('Remove “' + profile().name + '” and its settings?')], [
      button('Cancel', profiles), button('Delete', () => {
        settings.profiles.splice(settings.active, 1);
        settings.active = Math.min(settings.active, settings.profiles.length - 1);
        apply();
      }, 'danger')
    ]);
  }, 'danger');
  del.disabled = settings.profiles.length < 2;
  dialog('Profiles', [help('Select a profile to use it. Changes save automatically to the active profile.'), group],
    [del, button('Rename', () => editProfile('Rename')), duplicate, create]);
}

$('close').onclick = close;
$('profiles').onclick = profiles;
$('settings').onclick = preferences;
$('enable').onchange = e => send('enable', { enabled: e.target.checked });
$('tray').onclick = () => send('tray');
$('test').onclick = () => send('test');
$('triggerAdd').onclick = () => chooseSource('trigger');
$('targetAdd').onclick = () => chooseSource('target');
$('advanced').onclick = advanced;
$('exclusions').onclick = exclusions;
for (const mode of ['all', 'selected']) {
  $(mode).onclick = () => { profile().mode = mode; save(); };
}

window.cduckSettings = value => {
  if (settings && JSON.stringify(settings) === JSON.stringify(value)) return;
  if ($('popup').open) close();
  settings = value;
  document.body.inert = false;
  render();
};
window.cduckFrame = value => {
  frame = value;
  sources = new Map(frame.sources.filter(item => item.id).map(item => [item.id, item]));
  updateFrame();
};
document.body.inert = true;
if (window.ipc) send('ready');
else $('status').textContent = 'Open cDuck.exe to connect to Windows audio';
