// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

'use strict';

// Share the desktop's element, button, icon and IPC helpers. Only create the
// dialog contents while it is open. The worker owns the bounded event history.
window.cduckDiagnostics = (() => {
  const phases = {
    paused: 'Ducking off', listening: 'Listening', attack: 'Fading down',
    ducked: 'Ducking', hold: 'Holding', release: 'Fading back'
  };
  const modes = {isolated: 'Isolated app', session: 'Windows session', input: 'Windows mic', direct: 'Direct mic'};
  const states = {
    offline: 'Offline', muted: 'Muted', starting: 'Starting…', error: 'Cannot read',
    unavailable: 'Unavailable', live: 'Listening'
  };
  const roles = {trigger: 'Trigger', target: 'Target', excluded: 'Excluded', disabled: 'Disabled', other: 'Other'};
  const percent = value => Number.isFinite(value) ? Math.round(value) + '%' : '—';
  const db = value => Number.isFinite(value) ? Math.round(value) + ' dB' : '—';
  const reading = value => Number.isFinite(value) && value <= -80 ? 'Silent' : db(value);
  const tabs = {
    events: ['Activity', ['Local time', 'Event', 'Level / threshold', 'Reduction'],
      'No recent events', 'New triggers, volume changes and device connections appear here.'],
    triggers: ['Triggers', ['Trigger', 'State', 'Level', 'Threshold', 'Reduction'],
      'No audio triggers', 'Add an app or microphone under Triggers to see its readings.'],
    sessions: ['Sessions', ['Playback session', 'Role', 'State', 'Peak', 'Original', 'Current'],
      'No playback sessions', 'Start audio in an app to inspect its Windows volume.'],
    devices: ['Devices', ['Connected device', 'Type', 'Default'],
      'No audio devices', 'Connect a microphone, speakers or a headset to see them here.']
  };
  let ui;

  function text(node, value) {
    if (node.textContent !== value) node.textContent = value;
  }

  function visible(node, show) {
    if (node.hidden === show) node.hidden = !show;
  }

  function explain(frame, data) {
    const reasons = [];
    if (frame.testing) reasons.push('2-second preview');
    if (frame.pushToTalkHeld) reasons.push('Push to talk held');
    const active = data.triggers.filter(trigger => trigger.active);
    for (const trigger of active) reasons.push(trigger.name);
    if (reasons.length) {
      if (active.length === 1 && Number.isFinite(active[0].levelDb)) {
        reasons.push(reading(active[0].levelDb) + ' / ' + db(active[0].thresholdDb) + ' threshold');
      }
      if (!data.sessions.some(s => s.role === 'target')) reasons.push('No connected targets');
      return reasons.join(' · ');
    }
    if (data.phase === 'hold') return 'Waiting for the hold time to end';
    if (data.phase === 'release') return 'Restoring the previous volumes';
    if (data.phase === 'paused') return 'Enable ducking to respond to triggers';
    return 'Waiting for a trigger';
  }

  function clock(time) {
    const date = new Date(time);
    return [date.getHours(), date.getMinutes(), date.getSeconds()]
      .map(n => String(n).padStart(2, '0')).join(':') + '.' + String(date.getMilliseconds()).padStart(3, '0');
  }

  function eventRow(event) {
    const row = element('tr');
    const when = element('td', '', clock(event.time));
    when.title = new Date(event.time).toLocaleString();
    const action = element('td');
    const label = element('div', 'diag-event');
    label.dataset.kind = event.kind;
    label.append(element('strong', '', event.action));
    if (event.name) label.append(element('span', '', event.name));
    label.title = [event.action, event.name].filter(Boolean).join(' · ');
    action.append(label);
    const levels = Number.isFinite(event.thresholdDb)
      ? reading(event.levelDb) + ' / ' + db(event.thresholdDb) : '';
    const reduction = Number.isFinite(event.reduction) ? percent(event.reduction) : '';
    row.append(when, action, element('td', '', levels), element('td', '', reduction));
    return row;
  }

  // Events are immutable and arrive newest first. Only prepend new rows,
  // keeping the same event in view when the user scrolls back in time.
  function history(events) {
    const first = JSON.stringify(events[0]);
    const body = ui.body;
    if (first === ui.first && events.length === body.rows.length) return;
    const offset = ui.first ? events.findIndex(e => JSON.stringify(e) === ui.first) : -1;
    ui.first = first;
    if (offset < 0) {
      body.replaceChildren(...events.map(eventRow));
      return;
    }
    const anchor = ui.pane.scrollTop > 0 && body.firstElementChild;
    const top = anchor && anchor.offsetTop;
    body.prepend(...events.slice(0, offset).map(eventRow));
    while (body.rows.length > events.length) body.lastElementChild.remove();
    if (anchor) ui.pane.scrollTop += anchor.offsetTop - top;
  }

  function liveRow() {
    const row = element('tr');
    const name = element('td');
    const label = element('strong');
    const detail = element('small');
    name.append(label, detail);
    row.append(name);
    const cells = tabs[ui.tab][1].slice(1).map(() => element('td'));
    row.append(...cells);
    ui.body.append(row);
    return {row, label, detail, cells};
  }

  function renderRow(view, item) {
    let title = item.name, detail = '', tone = '', values;
    if (ui.tab === 'triggers') {
      detail = modes[item.mode];
      const status = !item.enabled ? 'Disabled' : item.active ? 'Triggered'
        : ui.frame.diagnostics.phase === 'paused' ? 'Paused' : states[item.status];
      tone = item.active ? 'active' : status === 'Cannot read' ? 'warning' : '';
      values = [status, reading(item.levelDb), db(item.thresholdDb), percent(item.reduction)];
    } else if (ui.tab === 'sessions') {
      detail = '#' + item.number + (item.isolated ? ' · Isolated · ' : ' · ') + item.device;
      const changed = Number.isFinite(item.original) && Number.isFinite(item.current)
        && Math.abs(item.original - item.current) > 0.05;
      tone = changed ? 'changed' : '';
      values = [roles[item.role], item.muted ? 'Muted' : item.active ? 'Active' : 'Idle',
        reading(item.peakDb), percent(item.original), percent(item.current)];
      const hint = item.isolated ? 'Shared peak from isolated app audio' : 'Windows session peak';
      if (view.cells[2].title !== hint) view.cells[2].title = hint;
    } else {
      const input = item.kind === 'input';
      tone = item.isDefault ? 'default' : '';
      values = [input ? 'Input' : 'Output', item.isDefault ? (input ? 'Communications' : 'Playback') : '—'];
    }
    if (view.row.dataset.tone !== tone) view.row.dataset.tone = tone;
    text(view.label, title);
    text(view.detail, detail);
    const tooltip = detail ? title + '\n' + detail : title;
    if (view.label.parentNode.title !== tooltip) view.label.parentNode.title = tooltip;
    values.forEach((value, i) => text(view.cells[i], value));
  }

  function update(frame) {
    if (!ui || !frame.diagnostics) return;
    if (!ui.frame) ui.exportButton.disabled = false;
    ui.frame = frame;
    const data = frame.diagnostics;
    const active = frame.testing || !['paused', 'listening'].includes(data.phase);
    ui.summary.classList.toggle('active', active);
    ui.summary.classList.toggle('paused', !active && data.phase === 'paused');
    text(ui.phase, frame.testing ? 'Previewing' : phases[data.phase]);
    const reason = explain(frame, data);
    text(ui.reason, reason);
    if (ui.reason.title !== reason) ui.reason.title = reason;
    text(ui.amount, percent(frame.reduction));
    visible(ui.warning, !!frame.error);
    text(ui.warning, frame.error || '');
    const noEvents = !data.events.length;
    if (ui.clear.disabled !== noEvents) ui.clear.disabled = noEvents;
    for (const key of Object.keys(tabs)) text(ui.buttons[key].lastChild, String(data[key].length));
    const items = data[ui.tab];
    visible(ui.empty, !items.length);
    visible(ui.table, !!items.length);
    if (ui.tab === 'events') return history(items);
    // Preserve the table and scroll position between meter samples.
    while (ui.rows.length > items.length) ui.rows.pop().row.remove();
    items.forEach((item, index) => renderRow(ui.rows[index] ??= liveRow(), item));
  }

  function select(tab) {
    if (tab === ui.tab) return;
    ui.tab = tab;
    for (const [key, entry] of Object.entries(ui.buttons)) {
      entry.setAttribute('aria-selected', String(tab === key));
      entry.tabIndex = tab === key ? 0 : -1;
    }
    ui.clear.hidden = tab !== 'events';
    ui.pane.setAttribute('aria-labelledby', ui.buttons[tab].id);
    const [name, headings, title, hint] = tabs[tab];
    ui.table = element('table');
    ui.table.dataset.tab = tab;
    ui.table.setAttribute('aria-label', name);
    const header = ui.table.createTHead().insertRow();
    for (const heading of headings) {
      const th = element('th', '', heading);
      th.scope = 'col';
      if (heading.startsWith('Level')) th.title = 'Trigger level after smoothing and detection gain';
      header.append(th);
    }
    ui.body = ui.table.createTBody();
    ui.empty = empty(title, hint);
    ui.empty.hidden = true;
    ui.pane.replaceChildren(ui.table, ui.empty);
    ui.pane.scrollTop = ui.pane.scrollLeft = 0;
    ui.first = null;
    ui.rows = [];
    if (ui.frame) update(ui.frame);
  }

  function close() {
    if (ui) ui.dialog.close();
  }

  function exported(ok) {
    if (!ui) return;
    ui.exportButton.disabled = false;
    ui.feedback.textContent = ok == null ? '' : ok ? 'Report saved.' : 'Could not save report.';
    ui.feedback.classList.toggle('failed', ok === false);
  }

  function open() {
    if (ui) return;
    const dialog = $('diagnostics');
    const title = element('h2');
    title.id = 'diag-title';
    title.append(icon('pulse'), 'Live diagnostics');
    const head = element('div', 'panel-head');
    head.append(title, tool('Close diagnostics', 'close', close));
    const summary = element('div', 'diag-summary');
    const info = element('div', 'copy');
    const phase = element('strong', '', 'Connecting…');
    phase.role = 'status';
    const reason = element('p');
    info.append(phase, reason);
    const amount = element('strong', 'diag-amount', '—');
    summary.append(info, amount, element('small', '', 'reduction'));
    const warning = element('p', 'diag-warning');
    warning.hidden = true;
    const strip = element('div', 'diag-strip');
    const menu = element('div', 'diag-tabs');
    menu.role = 'tablist';
    menu.setAttribute('aria-label', 'Diagnostic views');
    const pane = element('div', 'diag-pane');
    pane.role = 'tabpanel';
    pane.id = 'diag-pane';
    pane.tabIndex = 0;
    const buttons = {};
    for (const [key, [name]] of Object.entries(tabs)) {
      const entry = button(name, () => select(key));
      entry.role = 'tab';
      entry.id = 'diag-' + key;
      entry.setAttribute('aria-controls', pane.id);
      entry.append(element('span'));
      menu.append(entry);
      buttons[key] = entry;
    }
    menu.onkeydown = e => {
      const keys = Object.keys(tabs);
      const i = keys.indexOf(ui.tab);
      const index = {ArrowLeft: i - 1, ArrowRight: i + 1, Home: 0, End: keys.length - 1}[e.key];
      if (!Number.isInteger(index)) return;
      e.preventDefault();
      select(keys[(index + keys.length) % keys.length]);
      buttons[ui.tab].focus();
    };
    const clear = button('Clear history', () => send('clearDiagnostics'), 'text-button', 'delete');
    clear.disabled = true;
    clear.title = 'Clear the last 100 events from memory';
    strip.append(menu, clear);
    const foot = element('div', 'diag-footer');
    const feedback = element('span');
    feedback.role = 'status';
    const exportButton = button('Export report…', () => {
      feedback.textContent = '';
      exportButton.disabled = true;
      send('exportDiagnostics');
    }, 'add', 'tray');
    exportButton.disabled = true;
    foot.append(icon('shield'), element('small', '', 'Reports omit audio, app names and device names.'),
      feedback, exportButton);
    dialog.setAttribute('aria-labelledby', title.id);
    dialog.replaceChildren(head, summary, warning, strip, pane, foot);
    ui = {dialog, summary, phase, reason, amount, warning, buttons, clear, pane, feedback, exportButton};
    select('events');
    dialog.onclose = () => {
      send('diagnostics', {active: false});
      dialog.onclose = null;
      dialog.replaceChildren();
      ui = null;
    };
    dialog.showModal();
    buttons.events.focus();
    send('diagnostics', {active: true});
  }

  return {open, close, update, exported};
})();
