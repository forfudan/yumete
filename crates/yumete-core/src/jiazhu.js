// 雙行夾注, set as a printed book sets it: a note fills what is left of the
// line it starts in with two small lines, and goes on from the head of the
// next line. Where a line ends is the browser's to say, so each note is
// measured on the page and divided there, and again when the page is resized.
(function () {
  var CLOSING = "。，、；：！？）」』》〉〕】］｝”’";
  var cutter = typeof Intl !== "undefined" && Intl.Segmenter ? new Intl.Segmenter(undefined, { granularity: "grapheme" }) : null;
  var notes = [];

  function graphemes(text) {
    if (!cutter) return Array.from(text);
    var out = [];
    var found = cutter.segment(text)[Symbol.iterator]();
    for (var one = found.next(); !one.done; one = found.next()) out.push(one.value.segment);
    return out;
  }

  function closes(grapheme) {
    return grapheme !== undefined && CLOSING.indexOf(grapheme.charAt(0)) >= 0;
  }

  // Each note as written is one box of two lines. It becomes a run that
  // holds one box for every line of the text the note reaches into.
  function collect() {
    var found = document.querySelectorAll(".jiazhu");
    for (var i = 0; i < found.length; i++) {
      var run = document.createElement("span");
      var text = graphemes(found[i].textContent);
      found[i].parentNode.replaceChild(run, found[i]);
      if (text.length) notes.push({ run: run, text: text });
    }
  }

  // The block a note's lines are broken in: whether it runs down the page,
  // and where its lines end.
  function frame(run) {
    var block = run.parentNode;
    while (block.parentNode && block.parentNode.nodeType === 1) {
      var display = getComputedStyle(block).display;
      if (display !== "inline" && display !== "contents" && display.indexOf("ruby") !== 0) break;
      block = block.parentNode;
    }
    var style = getComputedStyle(block);
    var rect = block.getBoundingClientRect();
    var vertical = style.writingMode.indexOf("vertical") === 0;
    var limit = vertical
      ? rect.bottom - parseFloat(style.paddingBottom) - parseFloat(style.borderBottomWidth)
      : rect.right - parseFloat(style.paddingRight) - parseFloat(style.borderRightWidth);
    return { vertical: vertical, limit: limit };
  }

  // `count` graphemes from `at` as the two lines of a box: the first line
  // has the first half, the odd one too, and the second does not begin with
  // a closing mark.
  function fill(box, text, at, count) {
    var end = at + count;
    var half = at + Math.ceil(count / 2);
    while (half < end && closes(text[half])) half++;
    box.firstChild.textContent = text.slice(at, half).join("");
    box.lastChild.textContent = text.slice(half, end).join("");
  }

  function set(note) {
    var text = note.text;
    var run = note.run;
    var page = frame(run);
    run.textContent = "";
    var at = 0;
    while (at < text.length) {
      var most = text.length - at;
      var box = document.createElement("span");
      box.className = "jiazhu";
      box.style.whiteSpace = "nowrap";
      box.appendChild(document.createElement("span"));
      box.appendChild(document.createElement("span"));
      run.appendChild(box);
      // The smallest box says which line this part of the note is in.
      fill(box, text, at, 1);
      var rect = box.getBoundingClientRect();
      var line = page.vertical ? rect.left : rect.top;
      var column = parseFloat(getComputedStyle(box).fontSize) || 8;
      var room = page.limit - (page.vertical ? rect.top : rect.left);
      var fits = function (count, pad) {
        fill(box, text, at, count);
        box.style.paddingInlineEnd = pad ? pad + "px" : "";
        var now = box.getBoundingClientRect();
        var here = page.vertical ? now.left : now.top;
        var end = page.vertical ? now.bottom : now.right;
        return Math.abs(here - line) < column / 2 && end <= page.limit + 0.5;
      };
      var count = most;
      if (most > 1 && !fits(most)) {
        // The most graphemes that stay in this line: from a guess by the
        // room left, outwards in doubling steps, then by halves.
        var low = 1;
        var high = most;
        var probe = 2 * Math.floor(room / column);
        var step = 1;
        var under = false;
        var over = false;
        while (high - low > 1) {
          probe = Math.min(Math.max(probe, low + 1), high - 1);
          if (fits(probe)) {
            low = probe;
            under = true;
            probe = over ? (low + high) >> 1 : low + step;
          } else {
            high = probe;
            over = true;
            probe = under ? (low + high) >> 1 : high - step;
          }
          step *= 2;
        }
        count = low;
        // The next line of the text does not begin with a closing mark.
        while (count > 1 && closes(text[at + count])) count--;
      }
      // A part that is not the last takes the line to its end, so the next
      // part starts a line.
      var pad = 0;
      if (at + count < text.length) {
        while (pad < 4 * column && fits(count, pad + column)) pad += column;
      }
      fits(count, pad);
      at += count;
    }
  }

  function all() {
    for (var i = 0; i < notes.length; i++) set(notes[i]);
  }

  var waiting = 0;
  collect();
  all();
  if (document.fonts && document.fonts.ready) document.fonts.ready.then(all);
  window.addEventListener("resize", function () {
    clearTimeout(waiting);
    waiting = setTimeout(all, 100);
  });
})();
