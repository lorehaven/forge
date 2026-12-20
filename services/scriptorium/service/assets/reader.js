// The tracker of the reading view: it runs inside a chapter of an EPUB and reports how far the person has read.
// It saves the place (chapter and how far down) and the share of the book behind it, and adds links to the pages around.
(function () {
  var script = document.currentScript;
  if (!script) return;
  var data = script.dataset;
  var chapter = parseInt(data.chapter, 10);
  var chapters = parseInt(data.chapters, 10);
  var base = parseFloat(data.base) || 0;
  var span = parseFloat(data.span) || 0;
  var start = parseFloat(data.at) || 0;
  var ready = false;
  var timer = null;

  function fraction() {
    var root = document.documentElement;
    var room = root.scrollHeight - root.clientHeight;
    if (room <= 0) return 1;
    return Math.min(1, Math.max(0, window.scrollY / room));
  }

  function save() {
    if (!ready) return;
    var at = fraction();
    var last = chapter === chapters - 1 && at >= 0.98;
    var body = {
      percent: last ? 100 : Math.min(99, Math.round(base + at * span)),
      locator: 'c:' + chapter + ':' + at.toFixed(4)
    };
    if (last) body.status = 'read';
    fetch(data.api + '/books/' + encodeURIComponent(data.book) + '/progress', {
      method: 'PUT',
      credentials: 'same-origin',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
      keepalive: true
    });
  }

  function later() {
    if (timer) clearTimeout(timer);
    timer = setTimeout(save, 900);
  }

  function links() {
    var nav = document.createElement('nav');
    nav.style.cssText = 'display:flex;justify-content:space-between;gap:1rem;margin-top:3rem;font-family:sans-serif';
    [['previous', '← Previous'], ['next', 'Next →']].forEach(function (pair) {
      var href = data[pair[0]];
      var cell = document.createElement(href ? 'a' : 'span');
      if (href) cell.href = href;
      cell.textContent = href ? pair[1] : '';
      nav.appendChild(cell);
    });
    document.body.appendChild(nav);
  }

  links();
  window.addEventListener('load', function () {
    var root = document.documentElement;
    window.scrollTo(0, Math.max(0, root.scrollHeight - root.clientHeight) * start);
    ready = true;
    later();
  });
  window.addEventListener('scroll', later, { passive: true });
  document.addEventListener('visibilitychange', function () {
    if (document.visibilityState === 'hidden') save();
  });
  window.addEventListener('pagehide', save);
})();
