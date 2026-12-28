// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.
'use strict';

window.cduckPanel = (() => {
  let icons = new Map();
  let compact = false;
  let restoring;
  const rows = new Map();

  // Only the native icon worker can supply image data. Settings, including
  // imported profiles, supply a lookup key and never an image URL or path.
  function setIcon(box) {
    if (!box.dataset.app) return;
    const data = icons.get(box.dataset.app);
    if (data?.startsWith('data:image/png;base64,')) {
      const image = element('img');
      image.src = data;
      image.alt = '';
      image.draggable = false;
      image.onerror = () => box.replaceChildren(icon(box.dataset.type));
      box.replaceChildren(image);
    } else {
      box.replaceChildren(icon(box.dataset.type));
    }
  }

  function setCompact(value) {
    if (value === compact) return;
    compact = value;
    const control = $('compact');
    document.body.classList.toggle('compact', compact);
    control.title = compact ? 'Expand window' : 'Compact window';
    control.setAttribute('aria-label', control.title);
    control.setAttribute('aria-pressed', String(compact));
    control.replaceChildren(icon(compact ? 'expand' : 'compact'));
    send('compact', {active: compact});
  }

  function transfers() {
    const box = element('div', 'transfers');
    const load = button('Import profile', () => send('importProfile'), '', 'import');
    load.disabled = settings.profiles.length >= 32;
    if (load.disabled) load.title = 'Remove a profile before importing another.';
    const save = button('Export active', () => {
      const current = profile();
      dialog('Export profile', [
        help('Save “' + current.name + '” as a JSON file. It includes app names, audio rules, any specific microphone names and IDs, and the push-to-talk binding.'),
        help('Review it before sharing. Personal preferences, live audio and volume history stay on this PC.')
      ], [button('Back', profiles), action('Save file…', () => send('exportProfile'))]);
    }, '', 'export');
    const result = element('small');
    result.id = 'profileNotice';
    result.role = 'status';
    box.append(load, save, result);
    return box;
  }

  function importPreview(p) {
    const details = element('div', 'profile-preview');
    const info = (label, value) => {
      details.append(element('small', '', label), element('span', '', value));
    };
    info('New profile', p.name);
    const names = entries => entries.filter(s => s.enabled).map(appName).join(', ') || 'None';
    info('Triggers', names(p.triggers));
    info('Push to talk', p.pushToTalk ? shortcutName(p.pushToTalk) : 'Not set');
    info('Targets', p.mode === 'all' ? 'All except triggers' : names(p.targets));
    if (p.exclusions.length) info('Exclusions', p.exclusions.map(appName).join(', '));
    info('Reduction', p.reduction + '%');
    const notes = [details, help('Adds a new profile. Your current profile stays active.')];
    if (p.triggers.some(t => t.enabled && t.directInput && t.id.startsWith('input:'))) {
      notes.push(element('p', 'mic-notice', 'Direct mic metering is on. Selecting this profile can open your microphone outside calls.'));
    }
    if (p.triggers.some(t => t.id.startsWith('input:') && t.id !== defaultMic.id)) {
      notes.push(help('A specific microphone is saved. If it’s offline on this PC, select another in the trigger settings.'));
    }
    const dismiss = () => send('cancelImport');
    $('popup').addEventListener('close', dismiss, {once: true});
    const back = button('Cancel', () => {
      $('popup').removeEventListener('close', dismiss);
      dismiss();
      profiles();
    });
    const add = action('Add profile', () => {
      $('popup').removeEventListener('close', dismiss);
      add.disabled = true;
      send('addProfile');
    });
    dialog('Review import', notes, [back, add]);
  }

  window.cduckProfileResult = result => {
    if (result.preview) return importPreview(result.preview);
    if (result.error) {
      profiles();
      message(result.error);
    } else if (result.added || result.exported) {
      profiles();
      $('profileNotice').textContent = result.added
        ? 'Added “' + result.added + '”. Select it above to switch.'
        : 'Profile exported.';
    }
  };

  const percent = v => Number.isFinite(v) ? Math.round(v) + '%' : '—';
  const reason = {
    offline: 'Offline · cDuck will check when the app returns.',
    ambiguous: 'Several sessions could match. Waiting for an exact match.',
    changed: 'Volume changed outside cDuck. Your adjustment takes priority.',
    unavailable: 'Waiting for the Windows mixer.'
  };

  function recoveryRow(entry) {
    const row = element('div', 'recovery-row');
    const details = element('div', 'name');
    const name = element('strong');
    const device = element('small');
    details.append(name, device);
    const current = element('output');
    const original = element('output');
    const hint = element('small', 'restore-hint');
    const restore = button('Restore', () => {
      restoring = entry.token;
      restore.disabled = true;
      $('recoveryFeedback').textContent = 'Restoring volume…';
      send('restoreVolume', {token: restoring});
    });
    const glyph = avatar({name: entry.name, id: entry.name === 'System sounds' ? 'system' : 'app:' + entry.name.toLowerCase()});
    row.append(glyph, details, current, original, restore, hint);
    return {row, name, device, current, original, restore, hint};
  }

  function recovery(data) {
    if (!data) return;
    const {entries, result, unavailable} = data;
    const list = $('recoveryList');
    const feedback = $('recoveryFeedback');
    if (result && result.token === restoring) {
      restoring = null;
      feedback.textContent = result.message;
      feedback.classList.toggle('failed', !result.ok);
    }
    if (unavailable || !entries.length) {
      const state = unavailable ? 'unavailable' : 'empty';
      if (list.dataset.state !== state) {
        list.dataset.state = state;
        rows.clear();
        list.replaceChildren(unavailable
          ? empty('Volume history unavailable', 'Check the main window for a Windows audio or storage error.')
          : empty('No volumes to restore', 'Apps appear here while ducked or waiting to return to their original volume.'));
      }
      return;
    }
    if (list.dataset.state !== 'list') {
      list.dataset.state = 'list';
      const header = element('div', 'recovery-row recovery-head');
      for (const label of ['Playback session', 'Current', 'Original']) header.append(element('span', '', label));
      list.replaceChildren(header);
    }
    const tokens = new Set(entries.map(e => e.token));
    for (const [key, view] of rows) {
      if (!tokens.has(key)) { view.row.remove(); rows.delete(key); }
    }
    for (const item of entries) {
      let view = rows.get(item.token);
      if (!view) {
        view = recoveryRow(item);
        rows.set(item.token, view);
        list.append(view.row);
      }
      const live = item.status === 'ready';
      view.name.textContent = appName(item) + (item.number > 1 ? ' #' + item.number : '');
      view.name.title = item.name;
      view.device.textContent = item.device || 'Last set to ' + percent(item.last);
      view.device.title = view.device.textContent;
      view.current.textContent = percent(item.current);
      view.original.textContent = percent(item.original);
      view.hint.textContent = reason[item.status] || '';
      view.hint.hidden = live;
      view.restore.disabled = !live || !!restoring;
      view.restore.title = live ? 'Restore ' + view.name.textContent + ' to ' + view.original.textContent : view.hint.textContent;
      view.restore.setAttribute('aria-label', view.restore.title);
    }
  }

  $('compact').onclick = () => setCompact(!compact);
  $('recoveryOpen').onclick = () => {
    const list = $('recoveryList');
    list.replaceChildren(help('Checking saved volumes…'));
    list.dataset.state = 'loading';
    $('recoveryFeedback').textContent = '';
    $('recoveryFeedback').classList.remove('failed');
    $('recovery').showModal();
    send('recovery', {active: true});
  };
  $('recoveryClose').onclick = () => $('recovery').close();
  $('recovery').onclose = () => {
    restoring = null;
    rows.clear();
    $('recoveryList').replaceChildren();
    send('recovery', {active: false});
  };

  function update(frame) {
    if (frame.icons) {
      icons = new Map(Object.entries(frame.icons));
      document.querySelectorAll('.avatar[data-app]').forEach(setIcon);
    }
    const count = frame.recoveryCount || 0;
    $('recoveryCount').textContent = String(count);
    $('recoveryCount').hidden = !count;
    if ($('recovery').open) recovery(frame.recovery);
  }
  return {setIcon, transfers, update};
})();

// A fresh installation gets one short, optional setup. Keep choices in a
// draft so pressing Escape on either page still keeps the shipped defaults.
window.cduckSetup = () => {
  const draft = structuredClone(profile());
  const intro = (step, title) => {
    const block = element('div', 'setup-intro');
    const mascot = element('img');
    mascot.src = document.querySelector('.brand img').src;
    mascot.alt = '';
    const copy = element('div');
    copy.append(element('small', '', 'Quick setup  ·  ' + step + ' of 2'), element('strong', '', title));
    block.append(mascot, copy);
    return block;
  };
  const finish = () => {
    $('popup').removeEventListener('close', remember);
    settings.profiles[settings.active] = draft;
    close();
    save();
  };
  const first = () => {
    const content = [intro(1, 'What should lower your audio?')];
    for (const t of draft.triggers) {
      const mic = t.id === defaultMic.id;
      content.push(setting(mic ? 'When I speak' : 'When I hear Discord', t.enabled, on => { t.enabled = on; },
        mic ? 'Use the Windows communications mic meter. It may stay silent until you start a call.'
          : 'Listen to Discord playback, including notifications. App isolation helps keep game audio out.'));
    }
    content.push(help('Prefer push to talk? Turn off the mic trigger and set your key under Triggers after setup.'));
    dialog('Welcome to cDuck', content, [button('Use defaults', close), action('Next', second)]);
  };
  const second = () => {
    const example = element('p', 'setup-example');
    const show = () => {
      example.textContent = 'A game at 100% will drop to ' + (100 - draft.reduction) + '% during a conversation.';
    };
    show();
    const all = setting('Lower all other apps', draft.mode === 'all', on => {
      draft.mode = on ? 'all' : 'selected';
    }, 'Triggers keep their volume. Turn this off to pick individual apps with Add target after setup.');
    dialog('Set your mix', [
      intro(2, 'How quiet should other apps get?'), all,
      slider(draft, 'reduction', 'Reduction', 0, 100, '%', show), example,
      help('You can adjust the meters and preview your mix at any time.' + (settings.hotkey
        ? ' Press ' + shortcutName(settings.toggleKey || defaultToggleKey) + ' to pause or resume ducking.' : ''))
    ], [button('Back', first), action('Finish setup', finish)]);
  };
  const remember = () => send('save', {settings});
  $('popup').addEventListener('close', remember, {once: true});
  first();
};

if (window.ipc) send('ready');
