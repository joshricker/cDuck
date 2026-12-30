// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.
'use strict';

const indicatorEventDefaults = {activity: true, hotkey: true, output: true};
const indicatorSamples = [
  {name: 'While ducking', source: 'activity'},
  {name: 'Hotkey · On', source: 'hotkey', enabled: true},
  {name: 'Hotkey · Off', source: 'hotkey', enabled: false},
  {name: 'Output switch · On', source: 'output', enabled: true},
  {name: 'Output switch · Off', source: 'output', enabled: false}
];
const indicatorDefaults = {
  icon: true, title: true, source: true, amount: true, bar: true, primary: false,
  scale: 80, opacity: 90, background: 65, x: 100, y: 100, inset: 16, confirmationMs: 2000
};
const indicatorFields = [
  ['icon', 'Duck icon'], ['title', '“Ducking”'], ['source', 'Source'],
  ['amount', 'Reduction %'], ['bar', 'Level bar']
];
const indicatorLayouts = {
  Full: ['icon', 'title', 'source', 'amount', 'bar'],
  Compact: ['icon', 'amount'], 'Icon only': ['icon'],
  'Percentage only': ['amount'], 'Bar only': ['bar']
};
function indicatorLayout(style) {
  return Object.keys(indicatorLayouts).find(name =>
    indicatorFields.every(([key]) => style[key] === indicatorLayouts[name].includes(key))) || 'Custom';
}

let indicatorRequest = 0;
function editIndicator(draft, commit, back) {
  const style = draft.indicator;
  const events = draft.indicatorEvents;
  const panel = element('div', 'indicator-editor');
  const toolbar = element('div', 'indicator-toolbar');
  const stage = element('div', 'indicator-stage');
  const preview = element('img');
  preview.draggable = false;
  preview.alt = 'Sample ducking indicator';
  const region = element('div', 'indicator-area');
  const failed = element('span', '', 'Preview unavailable');
  failed.hidden = true;
  region.append(preview);
  stage.append(region, failed);
  const demo = button('', () => {
    if (timer) stop();
    else request(true);
  }, 'indicator-demo');
  demo.title = 'Try the selected sample without changing ducking or any volumes';
  const master = setting('Enabled', draft.showIndicator, value => { draft.showIndicator = value; });
  master.querySelector('input').setAttribute('aria-label', 'Enable on-screen indicator');
  const sample = element('select');
  sample.setAttribute('aria-label', 'Preview event');
  for (const {name} of indicatorSamples) sample.append(element('option', '', name));
  const firstSelected = () => indicatorSamples.findIndex(({source}) => events[source]);
  sample.selectedIndex = firstSelected();
  sample.onchange = refresh;
  const options = element('div', 'indicator-choices indicator-events');
  options.setAttribute('role', 'group');
  options.setAttribute('aria-label', 'When to show the indicator');
  const switches = new Map();
  for (const [key, name, help] of [
    ['activity', 'While ducking', 'Show the current reduction while audio is ducked'],
    ['hotkey', 'Hotkey', 'Show Ducking on or off when you use the shortcut'],
    ['output', 'Output switch', 'Show Ducking on or off when an output device rule changes it']
  ]) {
    const label = element('label');
    const field = element('input');
    field.type = 'checkbox';
    field.onchange = () => {
      events[key] = field.checked;
      if (field.checked) sample.selectedIndex = indicatorSamples.findIndex(s => s.source === key);
      else if (indicatorSamples[sample.selectedIndex].source === key) sample.selectedIndex = firstSelected();
      refresh();
    };
    switches.set(key, {field, label, help});
    label.append(field, document.createTextNode(name));
    options.append(label);
  }
  toolbar.append(master, options, demo);
  const samples = element('div', 'indicator-samples');
  const sampleLabel = element('label', '', 'Sample');
  sampleLabel.append(sample);
  const note = element('small', 'indicator-hint');
  samples.append(sampleLabel, note);
  panel.append(toolbar, stage, samples);

  // The native host renders the same image at 2× for this sample and the
  // desktop. Keep the sample independent of any real active trigger names.
  let timer, pending, lastPixels;
  const screenLabel = active => {
    demo.replaceChildren(icon(active ? 'close' : 'play'),
      document.createTextNode(active ? 'Stop preview' : 'Preview on screen'));
  };
  function stop() {
    if (timer) send('stopIndicatorPreview');
    clearTimeout(timer);
    timer = null;
    screenLabel(false);
  }
  function request(screen) {
    if (!panel.isConnected || !$('popup').open) return;
    clearTimeout(pending);
    pending = null;
    const {x, y, inset, primary, ...content} = style;
    const {source, enabled} = indicatorSamples[sample.selectedIndex];
    const confirmation = source === 'activity' ? null : {source, enabled};
    const pixels = JSON.stringify([content, confirmation]);
    if (!screen && pixels === lastPixels) return;
    lastPixels = pixels;
    send('previewIndicator', {id: ++indicatorRequest, style, accent: draft.accent, screen, confirmation});
    if (screen) {
      clearTimeout(timer);
      timer = setTimeout(stop, confirmation ? style.confirmationMs : 5000);
      screenLabel(true);
    }
  }
  window.cduckIndicatorPreview = (id, url) => {
    if (id !== indicatorRequest || !panel.isConnected) return;
    failed.hidden = !!url;
    preview.hidden = !url;
    if (url) preview.src = url;
  };
  window.cduckIndicatorError = error => {
    stop();
    message(error);
  };
  preview.onload = () => {
    preview.style.setProperty('--width', preview.naturalWidth / 2 + 'px');
  };
  screenLabel(false);

  const content = element('div', 'indicator-details');
  const layout = element('select');
  layout.setAttribute('aria-label', 'Indicator layout');
  for (const name of [...Object.keys(indicatorLayouts), 'Custom']) {
    const option = element('option', '', name);
    option.disabled = name === 'Custom';
    layout.append(option);
  }
  const fields = new Map();
  const choices = element('div', 'indicator-choices');
  for (const [key, name] of indicatorFields) {
    const label = element('label');
    const input = element('input');
    input.type = 'checkbox';
    input.setAttribute('aria-label', name);
    input.onchange = () => {
      style[key] = input.checked;
      refresh();
    };
    label.append(input, document.createTextNode(name));
    fields.set(key, input);
    choices.append(label);
  }
  layout.onchange = () => {
    const keys = indicatorLayouts[layout.value];
    for (const [key] of fields) style[key] = keys.includes(key);
    refresh();
  };
  content.append(layout, choices);

  const appearance = element('div', 'indicator-controls');
  const position = element('div', 'indicator-controls');
  const heading = (title, symbol) => {
    const h = element('h3', 'settings-title');
    h.append(icon(symbol), document.createTextNode(title));
    return h;
  };
  const sliders = new Map();
  function control(key, label, min, max, unit = '%') {
    const row = slider(style, key, label, min, max, unit, refresh);
    sliders.set(key, row.querySelector('input'));
    return row;
  }
  appearance.append(heading('Appearance', 'tune'),
    control('scale', 'Size', 50, 160),
    control('opacity', 'Overall opacity', 10, 100),
    control('background', 'Background opacity', 0, 100),
    control('confirmationMs', 'On/off duration', 500, 10000, ' ms'));
  sliders.get('confirmationMs').step = 100;
  sliders.get('confirmationMs').title = 'How long shortcut and output changes stay on screen';

  const display = element('select');
  display.setAttribute('aria-label', 'Display');
  for (const name of ['Active display', 'Primary display']) display.append(element('option', '', name));
  display.onchange = () => { style.primary = display.selectedIndex === 1; refresh(); };
  const location = heading('Position', 'app');
  location.append(display);
  const placement = element('div', 'indicator-placement');
  const anchors = element('div', 'indicator-anchors');
  anchors.setAttribute('role', 'group');
  anchors.setAttribute('aria-label', 'Snap to position');
  const buttons = [];
  for (const [i, name] of ['Top left','Top center','Top right','Middle left','Center','Middle right',
    'Bottom left','Bottom center','Bottom right'].entries()) {
    const x = i % 3 * 50;
    const y = Math.floor(i / 3) * 50;
    const snap = button('', () => { style.x = x; style.y = y; refresh(); });
    snap.title = name;
    snap.setAttribute('aria-label', name);
    anchors.append(snap);
    buttons.push({snap, x, y});
  }
  const axes = element('div', 'indicator-axes');
  axes.append(control('x', 'Horizontal', 0, 100), control('y', 'Vertical', 0, 100));
  placement.append(anchors, axes);
  position.append(location, placement, control('inset', 'Edge spacing', 0, 100, ' px'));
  panel.append(content, appearance, position);

  // Apply the same fractions to the space left after the image and edge
  // spacing. The sample is smaller than a monitor, so scale the inset down.
  function refresh() {
    const count = Object.values(events).filter(Boolean).length;
    for (const [key, {field, label, help}] of switches) {
      field.checked = events[key];
      field.disabled = count === 1 && field.checked;
      label.title = field.disabled ? 'Keep one event selected or switch off Enabled' : help;
    }
    note.textContent = sample.selectedIndex > 0
      ? 'On/off messages always show the state.'
      : 'Drag to position · Preview won’t change your volume';
    const visible = [...fields.keys()].filter(key => style[key]);
    for (const [key, input] of fields) {
      input.checked = style[key];
      input.disabled = visible.length === 1 && input.checked;
      input.parentNode.title = input.disabled ? 'Keep at least one detail visible' : '';
    }
    layout.value = indicatorLayout(style);
    display.selectedIndex = Number(style.primary);
    for (const {snap, x, y} of buttons) snap.setAttribute('aria-pressed', style.x === x && style.y === y);
    for (const [key, input] of sliders) input.setReading(style[key]);
    region.style.inset = Math.round(style.inset / 5) + 'px';
    preview.style.left = style.x + '%';
    preview.style.top = style.y + '%';
    preview.style.transform = 'translate(-' + style.x + '%, -' + style.y + '%)';
    // Coalesce rapid pointer events while updating continuously during drags.
    pending ??= setTimeout(() => request(!!timer), 40);
  }

  let grip;
  function drag(e) {
    const r = region.getBoundingClientRect();
    const box = preview.getBoundingClientRect();
    const percent = (offset, space) => Math.min(100, Math.max(0, Math.round(100 * offset / space)));
    if (r.width > box.width) style.x = percent(e.clientX - r.left - grip.x, r.width - box.width);
    if (r.height > box.height) style.y = percent(e.clientY - r.top - grip.y, r.height - box.height);
    refresh();
  }
  stage.onpointerdown = e => {
    if (e.button !== 0 || !e.isPrimary || !preview.naturalWidth) return;
    const box = preview.getBoundingClientRect();
    grip = e.target === preview ? {x: e.clientX - box.left, y: e.clientY - box.top}
      : {x: box.width / 2, y: box.height / 2};
    stage.setPointerCapture(e.pointerId);
    drag(e);
  };
  stage.onpointermove = e => { if (stage.hasPointerCapture(e.pointerId)) drag(e); };

  const reset = button('Reset to defaults', () => {
    Object.assign(style, indicatorDefaults);
    Object.assign(events, indicatorEventDefaults);
    sample.selectedIndex = 0;
    refresh();
  }, 'text-button');
  function visibilityChanged() {
    // The desktop stops its preview as soon as the window is hidden.
    if (document.hidden) {
      clearTimeout(pending);
      pending = null;
      stop();
    } else {
      lastPixels = null;
      request(false);
    }
  }
  function dispose() {
    clearTimeout(pending);
    stop();
    document.removeEventListener('visibilitychange', visibilityChanged);
    $('popup').removeEventListener('close', dispose);
    window.cduckIndicatorPreview = window.cduckIndicatorError = undefined;
  }
  const returnToSettings = button('Back to settings', () => { dispose(); back(); });
  document.addEventListener('visibilitychange', visibilityChanged);
  $('popup').addEventListener('close', dispose);
  dialog('On-screen indicator', [panel], [returnToSettings, reset, cancel(), commit]);
  returnToSettings.focus({preventScroll: true});
  refresh();
}
