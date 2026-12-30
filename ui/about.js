// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

'use strict';

// About shares the Settings dialog so returning preserves unsaved edits.
// Escape from a nested page goes back exactly one level.
function aboutPage(title, view, back, focus, extra) {
  const popup = $('popup');
  const goBack = () => { popup.oncancel = null; back(); };
  const leave = button(view.classList.contains('about-view') ? 'Back to settings' : 'Back to About', goBack);
  dialog(title, [view], extra ? [extra, leave] : [leave]);
  popup.oncancel = e => { e.preventDefault(); goBack(); };
  (focus || leave).focus({preventScroll: true});
}

function showAbout(back, returnTo) {
  if (!returnTo) $('popup').addEventListener('close', () => {
    $('popup').oncancel = null;
    window.cduckNotice = undefined;
  }, {once: true});
  const view = element('div', 'about-view');
  const brand = element('div', 'about-brand');
  const name = element('div');
  const title = element('h2', '', 'cDuck');
  title.append(element('span', '', 'v' + installedVersion));
  name.append(title, element('p', '', 'Automatic audio ducking for Windows'));
  brand.append(document.querySelector('.brand img').cloneNode(), name);
  const links = element('div', 'about-links');
  const news = button("What's new", () => showNews(() => showAbout(back, 'news')), '', 'wave');
  const notices = button('Licenses and notices', () => showNotices(() => showAbout(back, 'notices')), '', 'shield');
  links.append(news, notices);
  const terms = element('div', 'about-terms');
  terms.append(element('strong', '', '© 2026 Codec'), element('p', '',
    'You may modify and redistribute cDuck under the GNU GPL version 3 only, with an additional permission for WebView2. cDuck comes with no warranty.'));
  view.append(brand, links, terms);
  aboutPage('About cDuck', view, back, returnTo === 'notices' ? notices : news,
    button('Source on GitHub', () => send('projectPage'), 'text-button', 'external'));
}

function showNews(back) {
  const view = element('div', 'news-view');
  for (const [symbol, title, description] of [
    ['app', 'Customize the on-screen indicator', 'Pick its size, position, transparency and details. Set how long on/off messages appear for shortcuts and output switches.'],
    ['sound', 'Your own shortcut sounds', 'Choose a WAV, MP3 or OGG for each state, adjust the volume and stop a preview with a second click. Missing files fall back to Glass.'],
    ['restore', 'Automatic settings backups', 'cDuck saves a copy of your settings before an upgrade. Look for settings.before-v' + installedVersion + '.json next to settings.json.'],
    ['shield', 'About cDuck', 'Open Settings → About cDuck for these notes and offline licenses.']
  ]) {
    const row = element('div', 'news-item');
    const text = element('div');
    text.append(element('strong', '', title), element('p', '', description));
    row.append(icon(symbol), text);
    view.append(row);
  }
  const title = "What's new in cDuck v" + installedVersion;
  if (back) return aboutPage(title, view, back);
  const dismiss = action('Got it', close);
  dialog(title, [view], [dismiss]);
  $('popup').addEventListener('close', () => send('dismissNews'), {once: true});
  dismiss.focus();
}
window.cduckWhatsNew = () => showNews();

async function noticeText(key, encoded) {
  const bytes = Uint8Array.from(atob(encoded), c => c.charCodeAt(0));
  const stream = new Blob([bytes]).stream().pipeThrough(new DecompressionStream('deflate'));
  const text = await new Response(stream).text();
  if (key !== 'rust') return text;
  // Rust ships an HTML attribution document. Keep its markup inert and
  // present the license text and link destinations as plain, selectable text.
  const template = element('template');
  template.innerHTML = text;
  for (const link of template.content.querySelectorAll('a[href]')) {
    const destination = link.getAttribute('href');
    if (!destination.startsWith('#')) link.append(' (' + destination + ')');
  }
  template.content.querySelector('title')?.remove();
  return template.content.textContent.trim().replace(/\n(?:[ \t]*\n)+/g, '\n\n');
}

function showNotices(back) {
  const view = element('div', 'notice-view');
  const choice = element('select');
  choice.setAttribute('aria-label', 'License or notice');
  for (const [key, label] of [
    ['gpl', 'GNU GPL v3'], ['exception', 'WebView2 additional permission'],
    ['third', 'Third-party notices'], ['rust', 'Rust standard library']
  ]) {
    const option = element('option', '', label);
    option.value = key;
    choice.append(option);
  }
  const text = element('textarea');
  text.readOnly = true;
  text.spellcheck = false;
  text.setAttribute('aria-label', 'Notice text');
  view.append(choice, text, element('small', '', 'These documents are included in cDuck.exe and available offline.'));
  const done = () => { window.cduckNotice = undefined; back(); };
  window.cduckNotice = async (key, encoded) => {
    let contents;
    try {
      contents = await noticeText(key, encoded);
    } catch {
      contents = 'Could not open this document. The Windows ZIP also includes the license files.';
    }
    if (view.isConnected && choice.value === key) {
      text.value = contents;
      text.scrollTop = 0;
    }
  };
  choice.onchange = () => {
    text.value = 'Opening…';
    send('readNotice', {key: choice.value});
  };
  aboutPage('Licenses and notices', view, done, choice);
  choice.onchange();
}
