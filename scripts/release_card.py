#!/usr/bin/env python3
"""把一份發布說明畫成一張長圖，好轉進聊天羣。

    python3 scripts/release_card.py 0.3.0
    python3 scripts/release_card.py 0.3.0 --notes 草稿.md --out /tmp/card.png

發布說明從 GitHub 那一頁取（`gh release view`），也可以拿 `--notes` 指一個本地檔。
卡片上半是一幀**現拍的** yumete 畫面——`yumete --shot --html` 交出來的就是帶顏色、
按格子擺好的 HTML（連同畫它的樣式表），原樣嵌進去即可，不必先存成圖片再套進來。

Warning: **沒有 markdown 庫，也不裝一個。** 發布說明只用到列表、粗體、行內代碼、鏈接、代碼
塊這幾樣，而一個只認這幾樣的解析器是三十行的事（同 `Editor::outline`：標題就是行首那
幾個井號，不需要 parser）。真要用到別的語法，改這裏比裝一個依賴便宜。

要一個 Chromium 系的瀏覽器：Chrome，沒有就用 Edge。
"""
import argparse
import html
import pathlib
import re
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent.parent
CHROME = next(
    (path for path in (
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    ) if pathlib.Path(path).exists()),
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
)
# **一個用完就丟的瀏覽器**：不碰鑰匙圈、不讀使用者的設定檔，所以不彈任何系統對話框。
PROFILE = tempfile.mkdtemp(prefix="release-card-")
HEADLESS = [CHROME, "--headless", "--disable-gpu", "--use-mock-keychain",
            "--password-store=basic", f"--user-data-dir={PROFILE}"]

# **字體**。截圖那一塊的字體由 `--shot --html` 自帶的樣式表定（文楷等寬在前）；
# 每一格按欄號擺，所以字體再寬再窄也推不動別的格子。這裏只管正文與行內代碼。
MONO = '"LXGW WenKai Mono GB", "Sarasa Mono SC", Menlo, monospace'
SANS = '"LXGW WenKai GB", "PingFang SC", "Hiragino Sans GB", sans-serif'

# 墨香那幾個色，和編輯器裏量出來的一樣（`development.md` 的梯子那一節）。
PAPER = "#181A1D"
CHROME_RUNG = "#2B2C2E"
TEXT = "#D2CEC4"
GOLD = "#D8C99A"
QUIET = "#8A8883"


def shell(args, **kw):
    return subprocess.run(args, check=True, capture_output=True, text=True, **kw).stdout


def inline(text):
    """`代碼`、**粗**、[字](網址) —— 其餘原樣轉義。

    Warning: **先轉義再套標籤**，不能反過來：正文裏一個 `<` 會把後面整段吃掉。
    """
    out = html.escape(text)
    # Warning: **雙反引號先收，而且收完要藏起來。** ``  `s  `` 是「行內代碼裏本身有一個
    # 反引號」的寫法。讓單反引號那一條先跑，它會從中間切開；而**就算雙的先跑**，
    # 換出來的 `<code> `s </code>` 裏還留着那個反引號，單的那一條照樣會再吃一遍，
    # 出來是 `<code> <code>s </code> …`。所以先換成一個占位符，等別的規則都跑完再
    # 放回去——占位符裏沒有反引號、星號、方括號，誰也碰不到它。
    holes = []

    def stash(m):
        body = m.group(1)
        # CommonMark：兩頭各有一個空格就各去一個（`` `s `` 寫的是 「`s」）。
        if len(body) > 1 and body[0] == " " and body[-1] == " " and body.strip():
            body = body[1:-1]
        holes.append(body)
        return f"\x00{len(holes) - 1}\x00"

    out = re.sub(r"``(.+?)``", stash, out)
    out = re.sub(r"`([^`]+)`", r'<code>\1</code>', out)
    out = re.sub(r"\*\*([^*]+)\*\*", r"<b>\1</b>", out)
    out = re.sub(r"\[([^\]]+)\]\(([^)]+)\)", r'<a href="\2">\1</a>', out)
    out = re.sub(r"\x00(\d+)\x00", lambda m: f"<code>{holes[int(m.group(1))]}</code>", out)
    return out


def render(md):
    """那幾樣語法 → HTML。段落、`---`、代碼塊、列表（含一層縮進）、標題。

    **列表項的第二段**：緊跟在列表項下面、縮進兩格、又不是列表記號的
    那一行，接進同一項，另起一段。0.11.0 的中文稿有五條是兩段的，不認的話第二段掉
    出列表，頂格成了一個没有記號的段落。
    """
    out, lines, i = [], md.split("\n"), 0
    stack = 0  # 開着幾層 <ul>

    def close(to=0):
        nonlocal stack
        while stack > to:
            out.append("</ul>")
            stack -= 1

    while i < len(lines):
        line = lines[i].rstrip()
        if line.startswith("```"):
            close()
            i += 1
            code = []
            while i < len(lines) and not lines[i].startswith("```"):
                code.append(html.escape(lines[i]))
                i += 1
            out.append("<pre class=sh>" + "\n".join(code) + "</pre>")
        elif line.strip() == "---":
            close()
            out.append("<hr>")
        elif re.match(r"^#{1,4} ", line):
            close()
            n = len(line) - len(line.lstrip("#"))
            out.append(f"<h{n}>{inline(line[n:].strip())}</h{n}>")
        elif re.match(r"^(\s*)[-*] ", line):
            deep = 1 if line.startswith(("  -", "  *")) else 0
            while stack < deep + 1:
                out.append("<ul>")
                stack += 1
            close(deep + 1)
            out.append("<li>" + inline(line.lstrip().lstrip("-*").strip()) + "</li>")
        elif line.startswith("  ") and line.strip() and out and out[-1].endswith("</li>"):
            out[-1] = out[-1][: -len("</li>")] + "<p>" + inline(line.strip()) + "</p></li>"
        elif not line.strip():
            close()
        else:
            close()
            out.append("<p>" + inline(line.strip()) + "</p>")
        i += 1
    close()
    return "\n".join(out)


def page(version, body, shot, url, width=1080, pad=64, base=19.0):
    """一張卡片。

    Warning: **每行幾個字，是「正文字號」和「頁寬」的比，不是頁寬本身**。每行 20 到 30
    個字，手機上纔不吃力；正文 19px、版心 952px 一行排得下 50 個漢字，而縮窄頁面會把
    88 欄的終端截圖擠爆，所以動的是字號——版心與內邊距不變，字放大一倍。

    `base` 是正文字號，別的字號都是它的倍數（原來那一版的比例原樣留着），所以
    `--chars` 撥一下，整張卡片跟着走。
    """
    k = base / 19.0

    def px(n):
        return round(n * k, 1)

    # Warning: **只有正文按那個倍率放大，頁眉頁腳不跟**。
    # 第一版把 `k` 乘到了每一處，於是 46px 的標題成了 92px——「宇夢編輯器」五個字
    # 一行放不下，折成了「宇夢編輯/器」；頁腳同理，網址和 `Apache-2.0` 撞成了
    # `…v0.4.0Apache-2.0`。那兩條是裝飾與元信息，不是拿來讀的，所以走平方根：
    # 正文翻一倍，它們只大四成，版面的主次反而更清楚。
    def ch(n):
        return round(n * k**0.5, 1)
    return f"""<!doctype html><meta charset="utf-8"><style>
* {{ box-sizing: border-box }}
body {{ margin: 0; background: {PAPER}; width: {width}px;
  font: {base:.1f}px/1.9 {SANS};
  color: {TEXT}; }}
.card {{ padding: {px(56)}px {pad}px {px(48)}px }}
.top {{ display: flex; align-items: baseline; gap: {px(20)}px; margin-bottom: {px(8)}px }}
.name {{ white-space: nowrap; font-size: {ch(46)}px; font-weight: 600; color: {GOLD}; letter-spacing: .04em }}
.en {{ white-space: nowrap; font-size: {ch(22)}px; color: {QUIET}; letter-spacing: .12em }}
.ver {{ margin-left: auto; white-space: nowrap; font-size: {ch(30)}px; font-weight: 600; color: {PAPER};
  background: {GOLD}; padding: {px(2)}px {px(18)}px; border-radius: 4px }}
.rule {{ height: 3px; background: {GOLD}; margin: {px(18)}px 0 {px(34)}px }}
.shot {{ margin: 0 0 {px(34)}px; background: {PAPER};
  border: 1px solid {CHROME_RUNG}; border-radius: 6px; overflow: hidden }}
/* `--shot --html` 交出來的那一塊，原樣嵌進來：格子、框綫、縮放都歸它自帶的樣式表。
   字號的上限撥高，它就鋪滿這個框。 */
.shot .yumete-shot {{ --yumete-shot-size: 100px }}
p {{ margin: 0 0 {px(14)}px }}
h1, h2, h3, h4 {{ color: {GOLD}; margin: {px(30)}px 0 {px(12)}px; font-size: {px(26)}px }}
ul {{ margin: 0 0 {px(14)}px; padding-left: {px(26)}px }}
ul ul {{ margin: {px(6)}px 0 {px(2)}px }}
li {{ margin: 0 0 {px(10)}px }}
li p {{ margin: {px(8)}px 0 0 }}
b {{ color: #FFF6DD; font-weight: 600 }}
code {{ font: .9em {MONO}; color: {GOLD};
  background: {CHROME_RUNG}; padding: 1px {px(6)}px; border-radius: 3px }}
a {{ color: #8FC9E8; text-decoration: none }}
/* **折行，不切**：`scoop bucket add … scoop-bucket` 一行 66 字，框裏
   放得下 57 個，`pre` 的默認是把多出來的切掉。圖上的命令没人複製，折一行比少半個網址好。 */
pre.sh {{ background: {CHROME_RUNG}; color: {TEXT}; padding: {px(16)}px {px(20)}px;
  border-radius: 5px; margin: 0 0 {px(18)}px;
  white-space: pre-wrap; overflow-wrap: anywhere;
  font: {px(16)}px/1.6 {MONO} }}
hr {{ border: 0; border-top: 1px solid {CHROME_RUNG}; margin: {px(26)}px 0 }}
.foot {{ margin-top: {px(34)}px; padding-top: {px(20)}px; border-top: 1px solid {CHROME_RUNG};
  color: {QUIET}; font-size: {ch(17)}px; display: flex; justify-content: space-between;
  gap: {px(20)}px }}
.foot span:first-child {{ word-break: break-all }}
</style>
<div class=card>
  <div class=top>
    <span class=name>宇夢編輯器</span><span class=en>yumete</span>
    <span class=ver>{html.escape(version)}</span>
  </div>
  <div class=rule></div>
  <div class=shot>{shot}</div>
  {body}
  <div class=foot><span>{html.escape(url)}</span><span>Apache-2.0</span></div>
</div>
<script>
document.body.dataset.h = document.documentElement.scrollHeight;
</script>
"""


def shoot(work, out, scale=1.0, width=1080):
    """截一張**剛好那麼高**的圖。

    Warning: **`--screenshot` 截的是窗口，不是內容**——`--window-size=1080,4000` 出來的
    是一張下面拖着兩千像素黑地的圖。而這裏沒有 PIL 可以裁（系統 python 沒有）。

    辦法是跑兩遍：`--dump-dom` 印的是**腳本跑完之後**的 DOM，所以讓頁面把自己的高度
    寫進一個屬性，第一遍讀出來，第二遍按它截。多一次 Chrome 啓動，一秒的事。
    """
    high = subprocess.run(
        [*HEADLESS, "--virtual-time-budget=2000", "--dump-dom", str(work)],
        capture_output=True, text=True,
    ).stdout
    found = re.search(r'data-h="(\d+)"', high)
    tall = int(found.group(1)) if found else 4000
    # Warning: **清晰度靠 DPR，不靠把頁面做大**。`--window-size` 給的是 **CSS 像素**，Chrome 缺省 DPR 是 1，所以
    # 1080 的頁面出來就是 1080 的圖——在手機上放大看就是糊的。
    # `--force-device-scale-factor=2` 出 2160，版面一格不動。
    subprocess.run(
        [*HEADLESS, "--hide-scrollbars",
         f"--force-device-scale-factor={scale}",
         f"--screenshot={out}", f"--window-size={width},{tall}", str(work)],
        check=True, capture_output=True,
    )


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("version", help="例如 0.3.0")
    ap.add_argument("--notes", help="本地的發布說明，不給就問 GitHub")
    ap.add_argument("--out", help="出圖放哪，默認 local/figures/release-card-<版本>.png")
    ap.add_argument("--repo", default="forfudan/yumete")
    ap.add_argument("--size", default="88x22", help="截那一幀畫面多大")
    ap.add_argument(
        "--chars", type=float, default=25.0,
        help="正文一行排幾個漢字",
    )
    ap.add_argument(
        "--scale", type=float, default=2.0,
        help="出圖的像素倍率（DPR）。版面不變，只是更清晰",
    )
    ap.add_argument("--page-width", type=int, default=1080, help="卡片的 CSS 寬度")
    # Warning: **這一幀會被畫進卡片發出去，所以它只許出現手冊自己的內容。** 搜索面板
    # 列的是**命中那幾行的原文**——換一個查詢就等於換一批會上圖的句子。
    # **換默認之前把整幅掃一遍**（`--shot` 不帶 `--html` 就是純文本，grep 一下）。
    ap.add_argument(
        "--keys",
        default=":search\\nbiaodian\\e",
        help="截圖前先按哪幾個鍵（`--shot` 的寫法）",
    )
    ap.add_argument("--file", default="local/manual_tc.md", help="截圖用哪個檔（手冊已出倉，中文那一份在 local/）")
    ap.add_argument("--image", help="用這張截圖（png／jpg／webp）代替現拍的那一幀")
    a = ap.parse_args()

    # **版心定字號，字號定每行幾個字。** 版心 ＝ 頁寬減兩邊的內邊距（`.card` 的
    # 左右 padding，和 `page` 裏那個 `pad` 是同一個數）。
    pad = 64
    base = (a.page_width - 2 * pad) / a.chars
    if a.notes:
        notes = pathlib.Path(a.notes).read_text(encoding="utf-8")
    else:
        notes = shell(["gh", "release", "view", f"v{a.version}",
                       "--repo", a.repo, "--json", "body", "--jq", ".body"])

    # 一幀真畫面。Warning: **用倉根那個 `./yumete`**（`scripts/build.sh` 鏈的就是它），
    # 不是 `target/release/`——見記事本裏「跑的是哪個 yumete」。
    binary = HERE / "yumete"
    if a.image:
        # **一張給定的截圖**：原樣嵌進頁面，寬度鋪滿那個框。
        import base64
        picture = pathlib.Path(a.image)
        kind = {"jpg": "jpeg"}.get(picture.suffix.lstrip(".").lower(), picture.suffix.lstrip(".").lower())
        data = base64.b64encode(picture.read_bytes()).decode()
        shot = f'<img src="data:image/{kind};base64,{data}" style="display:block;width:100%;height:auto">'
    if not a.image and not binary.exists():
        sys.exit(f"找不到 {binary}——先 cargo build --release 並拷過去")
    shot = shot if a.image else shell([str(binary), f"--shot={a.size}", f"--keys={a.keys}",
                  "--html", a.file], cwd=HERE)
    url = f"https://github.com/{a.repo}/releases/tag/v{a.version}"
    # **生成物進 `local/`**。那個目錄本來就是為這種東西留的
    # ——`.gitignore` 裏一行 `/local/` 蓋住整棵樹，不必為每一種生成物再加一條規則，
    # 倉根也不會攢下一堆圖。
    out = pathlib.Path(a.out or HERE / "local" / "figures" / f"release-card-{a.version}.png")
    out.parent.mkdir(parents=True, exist_ok=True)
    work = out.with_suffix(".html")
    work.write_text(
        page(a.version, render(notes), shot, url, a.page_width, pad, base),
        encoding="utf-8",
    )

    shoot(work, out, a.scale, a.page_width)
    work.unlink()
    size = out.stat().st_size
    print(f"{out}  ({size / 1048576:.1f} MB)")
    print(f"  正文 {base:.1f}px，一行約 {a.chars:.0f} 個漢字；"
          f"出圖寬 {int(a.page_width * a.scale)}px（DPR {a.scale}）")


if __name__ == "__main__":
    main()
