#!/usr/bin/env bash
#
# Build yumete in release mode and place the compiled binary at the repository
# root as ./yumete (gitignored). This is the artifact intended for release via
# a Homebrew tap.
#
# By default it also compiles the Yume IME data tables and installs them into the
# user data directory (~/.local/share/yumete). Warning: **that directory is no longer
# searched for 碼表** — it shadowed the input method's own copy —
# so unless the 宇浩 IME is installed, name it under `[ime] data_dirs`; this
# script prints the line. The word list there is still read from it.
# Pass --no-data (or set YUMETE_SKIP_DATA=1) to build only the binary.
#
# Finally it points ~/.local/bin/yumete — and ~/.local/bin/ye, the short name —
# at the binary it just built, so `yumete` (or `ye`) typed in any directory is
# this build. Set YUMETE_BIN_DIR to link elsewhere, or
# --no-link to leave the global command alone. --profile=NAME builds with
# another Cargo profile, such as release-termux on a machine with little memory.
#
# On Windows, run this under **Git Bash** (or MSYS2): it is the same script,
# because the file list below must match `yume_core::data_manifest` and a second
# copy in PowerShell would be a second thing to forget to update. What differs
# is only the three things that are genuinely different — `.exe`, `%APPDATA%`,
# and that a symlink needs Developer Mode there, so the global command is a copy.
#
# Usage: scripts/build.sh [--no-data] [--no-link] [--profile=NAME]
set -euo pipefail

# Repository root (this script lives in <root>/scripts).
cd "$(dirname "$0")/.."
YUMETE_ROOT="$(pwd)"

# Windows under Git Bash / MSYS2 / Cygwin: a POSIX shell on a machine whose
# conventions are not POSIX. Everything below asks this rather than `uname`
# directly, so the three differences are named once.
case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*) WINDOWS=1 ;;
  *) WINDOWS=0 ;;
esac
EXE=""
[[ "$WINDOWS" == "1" ]] && EXE=".exe"

# A Windows path (`C:\Users\...`) as this shell can open it.
to_unix_path() {
  if command -v cygpath >/dev/null 2>&1; then
    cygpath -u "$1"
  else
    # No cygpath (a bare MSYS): `C:\x\y` → `/c/x/y`, which is what it mounts as.
    printf '/%s\n' "$(printf '%s' "$1" | sed 's|\\|/|g; s|^\([A-Za-z]\):|\L\1|')"
  fi
}

# Where the editor will look for its data — `yumete_config::data_dir()`, in
# shell. The two must agree or the tables are compiled somewhere nothing reads.
data_dir() {
  if [[ -n "${XDG_DATA_HOME:-}" ]]; then
    echo "$XDG_DATA_HOME/yumete"
  elif [[ "$WINDOWS" == "1" && -n "${APPDATA:-}" ]]; then
    echo "$(to_unix_path "$APPDATA")/yumete"
  else
    echo "$HOME/.local/share/yumete"
  fi
}

install_data=1
link_global=1
profile=release
for arg in "$@"; do
  case "$arg" in
    --no-data) install_data=0 ;;
    --no-link) link_global=0 ;;
    --profile=?*) profile="${arg#--profile=}" ;;
    *) echo "build.sh: unknown option '$arg'" >&2; exit 2 ;;
  esac
done
if [[ "${YUMETE_SKIP_DATA:-0}" == "1" ]]; then
  install_data=0
fi

# ---- IME data: compile the Yume tables and install them into the data dir -----
#
# yumete embeds yume-core and loads compiled tables at runtime from
# ~/.local/share/yumete. This reuses the sibling yume repository's data and its
# `yume-compile` tool.
#
# **The file list here must match `yume_core::data_manifest`**, which is the one
# place that says what a complete Yume data set is (see yume's
# local/development.md §4.1.1). `yumete-ime` loads by walking that manifest, so
# anything this script fails to produce is silently skipped at run time and only
# shows up as worse candidates — which is exactly the failure the manifest was
# introduced to stop. When yume adds a data file, add it here too.
#
# This script never writes into the yume tree: it only reads `yume/data` and
# builds `yume-compile`. Refreshing `yume/data` itself (yume's `gen_data.py`) is
# yume's own business and is deliberately not run from here.
install_ime_data() {
  local yume_root="${YUME_ROOT:-$YUMETE_ROOT/../yume}"
  if [[ ! -f "$yume_root/crates/yume-core/Cargo.toml" ]]; then
    echo "==> IME data: skipped (yume workspace not found at $yume_root — set YUME_ROOT)"
    return 0
  fi
  yume_root="$(cd "$yume_root" && pwd)"
  if [[ ! -f "$yume_root/data/ling.txt" ]]; then
    # Warning: **不是每個人都跑得了那條流水綫。** 源表在一個私有倉裏，所以「去跑一下
    # pipeline」對倉外的人是一條死路。出廠自帶
    # 的那幾張表是公開的，說出來比不說強。
    echo "==> IME data: skipped (no source tables in $yume_root/data)"
    echo "    那幾張源表在一個私有倉裏，不過**出廠自帶的碼表不用你管**："
    echo "    crates/yumete-tables fetches 宇浩拼音, 靈明, 星陳 and the sentence model"
    echo "    from the current Yume release once, into ~/.cache/yumete/tables"
    echo "    (or \$YUMETE_BUILTIN_DIR), and every build after uses them."
    echo "    Offline, the binary builds without them and the next build tries again."
    return 0
  fi

  local dest; dest="$(data_dir)"
  echo "==> IME data: compiling from $yume_root/data into $dest"

  local compiler="$yume_root/target/release/yume-compile$EXE"
  (cd "$yume_root" && cargo build --release -p yume-compile)

  # **Two directories, because yume says so.** As of yume's「Split the bundle
  # into data/ and schemes/」, `yume_core::data_manifest` names every shared file
  # under `data/` and every scheme's own under `schemes/` — so that a person who
  # brings their own 方案 replaces one directory and leaves the 字料 alone. The
  # editor loads by walking that manifest, so a file left in the old flat place
  # is not found and the failure is silent: worse candidates, or a scheme that
  # will not switch.
  #
  # Clear the tables we manage — including the names from older layouts, so a
  # data directory built by a previous yumete is not left with files the current
  # yume-core can no longer parse. User files (segmentation.txt) are preserved.
  rm -f "$dest"/{ling,xing,qing,lingming,xingchen,qingyun,riyue,symbols}.ytab \
        "$dest"/pinyin.yflb "$dest"/lang.{ywtb,ywl,ygram} \
        "$dest"/chaifen.ydiv "$dest"/zigen_{ling,xing,qing,lingming,xingchen,qingyun,riyue}.yzg \
        "$dest"/words_yuling.ywrd "$dest"/simptrad.txt \
        "$dest"/pinyin.ywtb "$dest"/chaifen{,_xing,_qing,_riyue}.yann
  rm -rf "$dest/charsets" "$dest/fonts" "$dest/data" "$dest/schemes"
  mkdir -p "$dest/data/charsets" "$dest/schemes"
  local shared="$dest/data" schemes="$dest/schemes"

  local d="$yume_root/data"
  for f in ling.txt pinyin.txt lang.txt words_yuling.txt chaifen.txt zigen_ling.txt \
           charsets/common.txt charsets/tonggui.txt charsets/harmonic.txt; do
    if [[ ! -f "$d/$f" ]]; then
      echo "!! required data file missing: $d/$f" >&2
      return 1
    fi
  done

  # The shared 符號表, extracted from 靈明's 碼表.
  "$compiler" "$d/ling.txt" "$dest/symbols-source.ytab"
  "$compiler" --symbols "$dest/symbols-source.ytab" "$shared/symbols.ytab"
  rm -f "$dest/symbols-source.ytab"

  # Multi-character words come from every code table on hand: a word is a fact
  # about the language, not about one 方案.
  local word_sources=()
  for f in "$d/ling.txt" "$d/xing.txt" "$d/qing.txt" "$d/riyue.txt"; do
    [[ -f "$f" ]] && word_sources+=("$f")
  done

  # 音節表, plus synthesised readings for the words only the code tables carry.
  # 詞頻表 and 詞彙表 come from lang.txt, share one cut-off, and must use the same
  # one or the words above the cut fall out of both. These three numbers are
  # yume's tuning (its docs/LANGUAGE-MODEL.md §4.6); yumete follows them.
  "$compiler" --pinyin "$d/pinyin.txt" "$shared/pinyin.yflb" \
    "${word_sources[@]}" --lang "$d/lang.txt" --lang-words 300000
  "$compiler" --weights "$d/lang.txt" "$shared/lang.ywtb" --max-entries 1250000
  "$compiler" --lexicon "$d/lang.txt" "$shared/lang.ywl" \
    "${word_sources[@]}" --max-entries 1250000

  # 全息拆分表 (shared by every scheme) with its 字集 tags, and the 單字白名單.
  local division_tags=("$d/charsets/tonggui.txt:簡")
  for spec in "charsets/tongfan.txt:繁" "charsets/guji.txt:古" \
              "charsets/tai.txt:臺" "charsets/gang.txt:港"; do
    [[ -f "$d/${spec%%:*}" ]] && division_tags+=("$d/${spec%%:*}:${spec##*:}")
  done
  "$compiler" --division "$d/chaifen.txt" "$shared/chaifen.ydiv" "${division_tags[@]}"
  "$compiler" --words "$d/words_yuling.txt" "$shared/words_yuling.ywrd"

  # 字集: slots 0–2 drive the input filters, the rest only list rows in a UI.
  for cs in common tonggui harmonic tongfan guji tai gang; do
    if [[ -f "$d/charsets/$cs.txt" ]]; then
      "$compiler" --charset "$d/charsets/$cs.txt" "$shared/charsets/$cs.ycs"
    fi
  done

  # Optional, copied not compiled: the language model (without it 整句 falls back
  # to plain word frequency) and the 簡繁 table (one annotation column).
  [[ -f "$d/lang.ygram" ]] && cp "$d/lang.ygram" "$shared/lang.ygram"
  [[ -f "$d/simptrad.txt" ]] && cp "$d/simptrad.txt" "$shared/simptrad.txt"

  # 字根表: one per scheme, ~1KB each, and each must be compiled against the very
  # .ydiv above — it indexes into that file's root order.
  # 靈明 is required; 星陳, 卿雲 and 日月 come along when their data is there.
  #
  # A 碼表 is installed as its source: the words and their order, shared
  # (`data/lexicon.txt`), and `schemes/<scheme>.codes.txt`. yume-core builds the
  # table on first use, and `--code-source` checks that it comes out the same.
  local code_sources=()
  pack_scheme() {
    local id="$1" scheme="$2"
    [[ -f "$d/$id.txt" && -f "$d/zigen_$id.txt" ]] || return 0
    "$compiler" --zigen "$scheme" "$d/zigen_$id.txt" \
      "$shared/chaifen.ydiv" "$schemes/zigen_$scheme.yzg"
    code_sources+=("$d/$id.txt|$schemes/zigen_$scheme.yzg")
  }
  pack_scheme ling lingming
  pack_scheme xing xingchen
  pack_scheme qing qingyun
  pack_scheme riyue riyue
  "$compiler" --code-source "$d/lang.txt" "$shared/chaifen.ydiv" "$dest" "${code_sources[@]}"

  # **The scheme files themselves** (#262). `discover()` scans `schemes/*.toml`
  # and nothing ever wrote one there, so every install ran on yume-core's five
  # compiled-in schemes and the whole of #169 was dead code in a shipped build.
  #
  # Warning: **Only a scheme whose table this build actually compiled.** A menu line
  # a writer can pick with no code table behind it is worse than a missing
  # line: switching to it leaves them with no candidates at all. So each copy
  # is gated on the 碼表 source that has just been written beside it.
  #
  # Warning: 冰雪 (`snow-*.toml`) stays out until yumete compiles what it needs.
  # These files are not decoration — they carry `[[word]]`, `fixed`, `abbrev`,
  # `select_keys` and the 頂功 rules, so taking one changes how typing behaves.
  local from="$yume_root/frontends/schemes"
  copy_scheme_file() {
    local table="$1" name="$2"
    [[ -f "$schemes/$table" && -f "$from/$name" ]] || return 0
    cp "$from/$name" "$schemes/$name"
  }
  if [[ -d "$from" ]]; then
    copy_scheme_file lingming.codes.txt lingming.toml
    copy_scheme_file xingchen.codes.txt xingchen.toml
    copy_scheme_file qingyun.codes.txt qingyun.toml
    copy_scheme_file riyue.codes.txt riyue.toml
    # 拼音 has no 碼表 of its own — its table is the shared `pinyin.yflb`,
    # so it is gated on that instead.
    if [[ -f "$shared/pinyin.yflb" && -f "$from/pinyin.toml" ]]; then
      cp "$from/pinyin.toml" "$schemes/pinyin.toml"
    fi
  fi

  # The bundled CJK root font, for terminals whose fallback chain lacks 宇浩's
  # PUA roots.
  if compgen -G "$d/fonts/*.ttf" >/dev/null 2>&1; then
    mkdir -p "$shared/fonts"
    cp "$d"/fonts/*.ttf "$shared/fonts/" 2>/dev/null || true
  fi

  # The segmenter's fallback list — a **generated** table, so it is not in the
  # repository either (see `crates/yumete-cjk/build.rs`). Cut from the same
  # `lang.txt` these tables came from; a release build downloads the identical
  # file from yume-release instead.
  if ! "${PYTHON:-python3}" "$YUMETE_ROOT/scripts/make_words.py" \
        --yume "$yume_root" --out "$shared/common_words.txt" >/dev/null; then
    echo "!! could not build the fallback word list (segmentation will be per-字)" >&2
  fi

  echo "==> IME data installed ($(ls -1 "$schemes"/*.codes.txt 2>/dev/null | wc -l | tr -d ' ') table(s), \
$(ls -1 "$schemes"/*.toml 2>/dev/null | wc -l | tr -d ' ') scheme(s) in $dest)"

  # Warning: **yumete 不再把這個目錄當碼表的來源**。它從前排在搜索順序
  # 的最前面，於是誰往裏拷過一份，那一份就永遠壓着宇浩輸入法自己那份——而後者是
  # 跟着安裝包更新的。一位 Linux 用戶正是這麼卡住的：包更新了，拼音照樣不能用。
  #
  # 詞表還在這裏讀（`keep_word_list_in`），所以這一步照舊；只有碼表那一半要自己
  # 指一句。裝了宇浩輸入法的人什麼都不用做——那一層本來就找得到。
  #
  # ⚠ **不替人改 config.toml**：TOML 的鍵歸最近的表頭，追加一段 `[ime]` 會把後面
  # 本來屬於別的表頭的鍵吃掉。印出來讓人自己貼。
  if ! yumete_config_names_the_data_dir "$dest"; then
    echo "    碼表要被讀到，還差一句——裝了宇浩輸入法就不用管，没裝就往"
    echo "    $(config_file) 裏寫："
    echo ""
    echo "      [ime]"
    echo "      data_dirs = [\"$dest\"]"
    echo ""
  fi
}

# 配置檔在哪——和 `yumete_config::config_dir` 同一條規矩。
config_file() {
  if [[ -n "${XDG_CONFIG_HOME:-}" ]]; then
    echo "$XDG_CONFIG_HOME/yumete/config.toml"
  elif [[ "$WINDOWS" == "1" && -n "${APPDATA:-}" ]]; then
    echo "$(to_unix_path "$APPDATA")/yumete/config.toml"
  else
    echo "$HOME/.config/yumete/config.toml"
  fi
}

# `[ime] data_dirs` 裏已經有這個目錄了嗎 —— 問得粗（只看字面），因為答錯的代價
# 只是多印四行提示。
yumete_config_names_the_data_dir() {
  local dir="$1" file
  file="$(config_file)"
  [[ -f "$file" ]] && grep -q "data_dirs" "$file" && grep -qF "$dir" "$file"
}

# **Data first, then the build.** Both `build.rs`es read the installed tables
# at compile time — the 碼表 for `yumete-ime`, the word list for `yumete-cjk` —
# so installing afterwards meant the first run of this script produced a binary
# with neither, and only the *second* run picked them up.
#
# Warning: Which is why `install_ime_data` is **defined above this line**: bash binds
# a function name when it reads the definition, not when the script starts, so
# a call placed before it fails with `command not found`, so this call stays
# below the definition.
if [[ "$install_data" == "1" ]]; then
  install_ime_data
else
  echo "==> IME data: skipped (--no-data)"
fi

cargo build --profile "$profile"
cp "target/${profile}/yumete$EXE" "./yumete$EXE"

# On macOS, `strip = true` invalidates the linker's ad-hoc code signature, and
# AMFI then kills the binary on launch (SIGKILL). Re-sign it ad-hoc.
if [[ "$(uname)" == "Darwin" ]]; then
  codesign --sign - --force ./yumete
fi

echo "Built ./yumete$EXE ($("./yumete$EXE" --version))"


# ---- The global `yumete`: one symlink, so every build is the one on PATH -----
#
# Testing the editor means opening real manuscripts in whatever directory they
# live in, so `yumete` has to work from anywhere — and it has to be *this*
# build, not one from last week. A symlink is what makes that true without a
# second install step: `./yumete` is rewritten above, and the link already
# points at it, so the global command follows every build for free.
#
# It refuses to touch anything it did not put there. A real file at that path
# is somebody else's install (a tap, a manual copy), and silently replacing a
# binary the user installed on purpose is exactly the kind of thing a build
# script must not do.
# Put one name in the bin directory, pointing at the binary just built.
#
# Called twice: `yumete`, the name the binary is built under and the one every
# document uses, and `ye` — **y**ume **e**ditor, the one that gets typed, the
# way nobody types `helix`. One binary, two names; the short one is a
# convenience, not a rename (#401).
link_one() {
  local bin_dir="$1"
  local name="$2"
  local link="$bin_dir/$name"

  # On Windows a symlink needs Developer Mode or an elevated shell, and a build
  # script must not need either — so the global command is a **copy**, and the
  # cost is that it is only as new as the last build that ran this step.
  if [[ "$WINDOWS" == "1" ]]; then
    cp "$YUMETE_ROOT/yumete$EXE" "$link$EXE"
    echo "==> global $name: $link$EXE (a copy: a symlink needs Developer Mode)"
    return 0
  fi
  # Somebody else's program of that name, or their own script: not ours to
  # replace. `ye` is a short name, so this matters more for it than for
  # `yumete`.
  if [[ -e "$link" && ! -L "$link" ]]; then
    echo "==> global $name: skipped ($link is a real file, not ours — remove it or set YUMETE_BIN_DIR)"
    return 0
  fi
  ln -sfn "$YUMETE_ROOT/yumete" "$link"
  echo "==> global $name: $link -> $YUMETE_ROOT/yumete"
}

link_globally() {
  local bin_dir="${YUMETE_BIN_DIR:-$HOME/.local/bin}"

  mkdir -p "$bin_dir"
  link_one "$bin_dir" "yumete"
  link_one "$bin_dir" "ye"

  # A link nothing can reach is not an install. `command -v` would find the one
  # we just made even if the directory is absent from PATH — via the shell's
  # own lookup of an absolute path — so ask PATH itself.
  case ":$PATH:" in
    *":$bin_dir:"*) ;;
    *) echo "!! $bin_dir is not on PATH — add it, or 'yumete' (and 'ye') from another directory is still the old one" >&2 ;;
  esac
}

if [[ "$link_global" == "1" ]]; then
  link_globally
else
  echo "==> global yumete: skipped (--no-link)"
fi

# 順帶說一句 target/ 有多大。只報告，不刪（scripts/target_size.sh 的註釋說了為什麼）。
scripts/target_size.sh || true
