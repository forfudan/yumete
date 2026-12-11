//! **那張設置表和 `RawConfig` 對不對得上** —— 讀源碼核，不靠記性。
//!
//! Warning: **少一項是一個無聲的洞**：加了新設定而忘了加進 `settings_ui::SETTINGS`，
//! 面板上就没有它，而編譯照過、面板照樣顯示別的設定的對的值。記事本裏那條「全局
//! 設置加一項要動三處，漏掉第三處編譯照過、面板照樣顯示對的值」說的就是這一族。
//!
//! 讀源碼是這個倉已有的辦法（`yumete-core/tests/suite/messages.rs` 讀 `say!`）——
//! Rust 没有反射，而一張**手抄的**字段名單正是這條測試要防的東西。

use std::collections::BTreeSet;

/// `struct RawXxx { … }` 裏那些 `名字: 類型,` 的名字。
fn fields_of(source: &str, what: &str) -> Vec<String> {
    let start = match source.find(&format!("\nstruct {what} {{")) {
        Some(at) => at,
        None => panic!("找不到 struct {what}"),
    };
    let end = source[start..]
        .find("\n}")
        .map(|n| start + n)
        .unwrap_or(source.len());
    // A `#[serde(flatten)]` field is not a key of its own: it holds the
    // keys no other field names (`[keys]`'s modes that do not exist).
    let mut flattened = false;
    source[start..end]
        .lines()
        .filter_map(|line| {
            let line = line.trim_end();
            if std::mem::replace(&mut flattened, line.trim() == "#[serde(flatten)]") {
                return None;
            }
            let name = line.strip_prefix("    ")?;
            // `    名字: 類型,` —— 屬性、註釋、嵌套都不是這個形狀。
            let (name, _) = name.split_once(':')?;
            let ok = !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c == '_' || c.is_ascii_digit());
            ok.then(|| name.to_string())
        })
        .collect()
}

/// 每一個 `RawXxx` 的字段，寫成 `表.鍵`。
fn every_key() -> BTreeSet<String> {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs"),
    )
    .expect("yumete-config/src/lib.rs");
    let mut out = BTreeSet::new();
    for (table, what) in [
        ("editor", "RawEditor"),
        ("theme", "RawTheme"),
        ("panel", "RawPanel"),
        ("ime", "RawIme"),
        ("keys", "RawKeys"),
        ("export", "RawExport"),
        ("ghost_text", "RawGhostText"),
    ] {
        let found = fields_of(&source, what);
        assert!(!found.is_empty(), "{what} 一個字段都没讀出來——形狀變了？");
        for key in found {
            out.insert(format!("{table}.{key}"));
        }
    }
    out
}

/// **那七張表就是 `RawConfig` 裏所有結構體形狀的表** —— 再加一張，這條紅。
///
/// Warning: [`every_key`] 走的是一張**手抄**的表名單子，而那個模組的文檔自己寫着「一張
/// 手抄的字段名單正是這條測試要防的東西」。手抄的表名單子是同一件事，只是矮了一層：
/// 加一個 `RawFoo` 進 `RawConfig` 而忘了加進那張單子，它底下每一個鍵都没人管，而
/// 「每個設定都有着落」那條照樣綠。
///
/// Warning: **鍵集開放的表不算**（`syntax`/`sidebar`/`language`/`lsp`，都是
/// `HashMap`）：它們的鍵是擴展名、面板名、語言名——任意的，數不出一張名單來，所以
/// 「每個鍵都有着落」對它們没有意義。`NOT_IN_THE_PANEL` 的判準二說的就是這一族。
#[test]
fn the_seven_tables_are_every_table_that_has_a_shape() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs"),
    )
    .expect("yumete-config/src/lib.rs");
    let start = source
        .find("\nstruct RawConfig {")
        .expect("struct RawConfig");
    let end = source[start..]
        .find("\n}")
        .map(|n| start + n)
        .unwrap_or(source.len());
    let shaped: Vec<String> = source[start..end]
        .lines()
        .filter_map(|line| {
            let (name, ty) = line.trim().trim_end_matches(',').split_once(": ")?;
            // `RawEditor` 有形狀；`HashMap<…>` 没有。
            ty.starts_with("Raw").then(|| name.to_string())
        })
        .collect();
    assert!(
        shaped.len() >= 5,
        "一個帶形狀的表都没讀出來——`RawConfig` 的寫法變了？"
    );
    let walked = [
        "editor",
        "theme",
        "panel",
        "ime",
        "keys",
        "export",
        "ghost_text",
    ];
    let missed: Vec<&String> = shaped
        .iter()
        .filter(|t| !walked.contains(&t.as_str()))
        .collect();
    assert!(
        missed.is_empty(),
        "`RawConfig` 多了帶形狀的表而 `every_key` 没走它：{missed:?}\n         走它（把表名加進 `every_key`），那張表底下的每個鍵纔算有人管。"
    );
}

#[test]
fn every_setting_names_a_key_that_exists() {
    let real = every_key();
    use yumete_config::settings_ui::{SETTINGS, THEME_COLOURS};
    let wrong: Vec<String> = SETTINGS
        .iter()
        .chain(THEME_COLOURS)
        .map(|s| s.path())
        .filter(|path| !real.contains(path))
        .collect();
    assert!(
        wrong.is_empty(),
        "設置表裏這幾個鍵 `RawConfig` 裏没有——改了名字，還是打錯了？\n  {}",
        wrong.join("\n  ")
    );
}

#[test]
fn every_key_is_either_in_the_panel_or_accounted_for() {
    use yumete_config::settings_ui::{LATER, NOT_IN_THE_PANEL, SETTINGS, THEME_COLOURS};
    let spoken: BTreeSet<String> = SETTINGS
        .iter()
        .chain(THEME_COLOURS)
        .map(|s| s.path())
        .chain(LATER.iter().map(|s| s.to_string()))
        .chain(NOT_IN_THE_PANEL.iter().map(|s| s.to_string()))
        .collect();
    let missing: Vec<String> = every_key()
        .into_iter()
        .filter(|k| !spoken.contains(k))
        .collect();
    assert!(
        missing.is_empty(),
        "這幾個設定没人管——放進 SETTINGS（做了）、LATER（還没輪到）或 \
         NOT_IN_THE_PANEL（有理由不做）裏的一張：\n  {}",
        missing.join("\n  ")
    );
}

#[test]
fn nothing_is_listed_twice() {
    use yumete_config::settings_ui::{LATER, NOT_IN_THE_PANEL, SETTINGS, THEME_COLOURS};
    let mut seen = BTreeSet::new();
    let mut twice = Vec::new();
    for path in SETTINGS
        .iter()
        .chain(THEME_COLOURS)
        .map(|s| s.path())
        .chain(LATER.iter().map(|s| s.to_string()))
        .chain(NOT_IN_THE_PANEL.iter().map(|s| s.to_string()))
    {
        if !seen.insert(path.clone()) {
            twice.push(path);
        }
    }
    assert!(
        twice.is_empty(),
        "同一個鍵列了兩遍：\n  {}",
        twice.join("\n  ")
    );
}

/// 取值域是**抄 `into_config`** 的，所以至少要自洽。
#[test]
fn every_range_is_a_range() {
    use yumete_config::settings_ui::{Kind, SETTINGS};
    for setting in SETTINGS {
        if let Kind::Count { low, high, .. } = setting.kind {
            assert!(
                low <= high,
                "{} 的範圍是反的：{low}..{high}",
                setting.path()
            );
        }
        if let Kind::Pick(choices) = setting.kind {
            assert!(
                choices.len() >= 2,
                "{} 只有一個選項，那不是幾選一",
                setting.path()
            );
        }
    }
}

// ── 出廠值那一欄 ────────────────────────────────────────────────────────
//
// `Setting::factory` 是**抄來的**字面量（面板要說「你没設，出廠是這個」），所以
// 它一定會漂——除非有人盯着。下面兩條就是盯着的那兩隻眼睛，而且**都不寫一行
// per-key 的代碼**：表長到八十七項的那天，它們照樣管用。

/// **出廠態 —— 讀一份什麽都没說的配置。**
///
/// Warning: **不是 `Config::default()`。** 那一個的 `lsp` 是空的，而 `into_config` 會替
/// 没寫 `[lsp.*]` 的配置填上出廠的三個語言服務器（`factory_servers`）。面板眼裏的
/// 「出廠」是後者：一份空配置跑出來的樣子。
fn nothing_said() -> yumete_config::Config {
    yumete_config::Config::from_toml("")
}

/// 一項設定拼成一行 toml。
fn one(setting: &yumete_config::settings_ui::Setting, value: &str) -> String {
    format!("[{}]\n{} = {}\n", setting.table, setting.key, value)
}

/// **把整張表的出廠值拼成一份配置讀回來，必須就是出廠設定。**
///
/// 抄錯一個數當場紅。
#[test]
fn every_factory_value_really_is_the_factory_value() {
    use yumete_config::settings_ui::SETTINGS;
    use yumete_config::Config;
    for setting in SETTINGS {
        let built = Config::from_toml(&one(setting, setting.factory));
        assert_eq!(
            built,
            nothing_said(),
            "{} 的出廠值寫的是 {}，而那不是出廠設定",
            setting.path(),
            setting.factory
        );
    }
}

/// **再逐項餵一個不是出廠的值，必須真的改出點什麽來。**
///
/// Warning: **這一條纔是硬的**，上面那條單獨立不住：`RawConfig` 是
/// `#[serde(deny_unknown_fields)]`，而 `Config::from_toml` 讀不進去就
/// `unwrap_or_default()`——**鍵名打錯一個字母，整份被默默丟掉，於是「等於出廠
/// 設定」照樣成立**，上面那條全綠。這一條問的是反面：既然改了，就該有東西動。
#[test]
fn a_value_that_is_not_the_factory_one_actually_lands() {
    use yumete_config::settings_ui::{Kind, SETTINGS};
    use yumete_config::Config;
    for setting in SETTINGS {
        // 一個**一定不是**出廠的值，從 `Kind` 推出來——不手寫。
        let other = match setting.kind {
            Kind::Tick => match setting.factory {
                "true" => "false".to_string(),
                _ => "true".to_string(),
            },
            Kind::Count { low, high, .. } => {
                let now: usize = setting.factory.parse().unwrap_or(low);
                match now == low {
                    true => high.to_string(),
                    false => low.to_string(),
                }
            }
            // Warning: **每一個詞都要試，不是只試第一個。** `find(|w| *w != now)`
            // 只取排在最前面的那個非出廠詞，十六組幾選一裏**四十六個詞只有十六個
            // 被試過**：一個不存在的詞（比如 `ime.system` 寫錯的那種）排第二還逮得
            // 到，排第三就逃掉了。
            Kind::Pick(choices) | Kind::PickOr(choices) => {
                let now = setting.factory.trim_matches('"');
                for choice in choices.iter().filter(|c| c.word != now) {
                    assert_ne!(
                        Config::from_toml(&one(setting, &format!("\"{}\"", choice.word))),
                        nothing_said(),
                        "{} 設成 {:?} 之後什麽都没變——那個詞 `into_config` 不認得，\
                         而面板照樣讓人選、照樣寫進 toml",
                        setting.path(),
                        choice.word
                    );
                }
                continue;
            }
            // Each end of the range, one column: neither is the empty list
            // the factory gives.
            Kind::Columns { low, high } => {
                for column in [low, high] {
                    assert_ne!(
                        Config::from_toml(&one(setting, &format!("[{column}]"))),
                        nothing_said(),
                        "{} 設成 [{column}] 之後什麽都没變",
                        setting.path()
                    );
                }
                continue;
            }
            // 一段自己打的字没有「另一個值」可推——跳過，那一族靠上面那條。
            // A page holds rows of its own (`panel.rs` tests the flavour's).
            Kind::Text | Kind::Page | Kind::Colour => continue,
        };
        assert_ne!(
            Config::from_toml(&one(setting, &other)),
            nothing_said(),
            "{} 設成 {other} 之後什麽都没變——鍵名打錯了？（打錯的話整份配置被丟掉，\
             而丟掉之後正好等於出廠設定，所以另一條測試是綠的）",
            setting.path()
        );
    }
}

/// **Each of the theme's colours lands**: set to a colour no theme has, the
/// config reads differently, so the key is one `into_config` takes; and
/// every theme gives each of them a colour of its own for the page to show.
#[test]
fn every_theme_colour_lands_and_every_theme_has_it() {
    use yumete_config::settings_ui::{Kind, THEME_COLOURS};
    use yumete_config::{Config, ThemeConfig};
    assert_eq!(THEME_COLOURS.len(), 24);
    for setting in THEME_COLOURS {
        assert_eq!(setting.kind, Kind::Colour);
        // Named by a message of its own, tagged by its key.
        assert_eq!(
            setting.label,
            format!("settings.theme.colour.{}", setting.key.replace('_', "-"))
        );
        assert_ne!(
            Config::from_toml(&one(setting, r##""#010203""##)),
            nothing_said(),
            "{} set to #010203 changed nothing",
            setting.path()
        );
        assert!(
            ThemeConfig::default().colour(setting.key).is_some(),
            "{}",
            setting.path()
        );
    }
}

/// **面板停得到的每一個值，編輯器都得原樣收下。**
///
/// Warning: **這一條是「面板顯示的值不是編輯器用的值」那一族的網。** `into_config` 有幾
/// 處的域是**斷的**——`zong_length` 是「0，或者 4 到 64」，`tatechuyoko` 是「0，或者
/// 2 到 8」。把 `low` 寫成 0，面板就停得到 1/2/3，寫進檔裏而編輯器按 4 排版，**編譯
/// 照過、別的測試照綠**。
///
/// 判準不用反射也說得出來：**域裏相鄰的兩個值，讀回來的 `Config` 必須不同**。
/// 一樣就說明其中一個被鉗掉了——它不在域裏，而面板讓人停在了那裏。
#[test]
fn every_value_the_panel_can_set_is_its_own() {
    use yumete_config::settings_ui::{Kind, SETTINGS};
    use yumete_config::Config;
    for setting in SETTINGS {
        let Kind::Count {
            low,
            high,
            zero,
            off,
        } = setting.kind
        else {
            continue;
        };
        // 域：`low..=high`，再加上 0 —— **只有 `low > 0` 的時候**。
        //
        // Warning: **`zero` 有兩種意思，這裏要分開。** `zong_length` 的 0 在域**外面**
        // 另成一檔（域是 4..64）；`indent` 的 0 就在域裏（0..8），`zero` 只是替
        // 它取了個名字（「不縮進」）。判準是 `low`：大於 0 纔說明 0 是另一檔。
        // 負數那一檔（`off`）在域的最下面，`-1` 一個值。
        let mut domain: Vec<i64> = Vec::new();
        if off.is_some() {
            domain.push(-1);
        }
        if zero.is_some() && low > 0 {
            domain.push(0);
        }
        domain.extend(low as i64..=high as i64);
        for pair in domain.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            assert_ne!(
                Config::from_toml(&one(setting, &a.to_string())),
                Config::from_toml(&one(setting, &b.to_string())),
                "{} 設成 {a} 和設成 {b} 讀回來一模一樣——其中一個被 into_config 鉗掉了，\
                 而面板讓人停在那裏（域是斷的？`low` 該是最小的**非零**值）",
                setting.path()
            );
        }
    }
}

/// **出廠值那一欄要是一個讀得出來的 toml 值，而且類型對得上。**
///
/// Warning: **上面那兩條堵不住引號。** `Pick` 的 `factory` 少寫一對引號（`horizontal`
/// 而不是 `"horizontal"`）→ toml 解析失敗 → `from_toml` 走 `unwrap_or_default()`
/// → **和空配置逐位元組相同** → 第一條綠；第二條自己拼 `format!("\"{other}\"")`，
/// 永遠帶引號 → 也綠。而面板會拿 `horizontal` 去和 `written()` 出來的
/// `"horizontal"` 比，`settle` 就判不出「轉回原值」。
#[test]
fn every_factory_value_parses_as_the_kind_it_says_it_is() {
    use yumete_config::settings_ui::{Kind, SETTINGS};
    for setting in SETTINGS {
        let one = format!("v = {}\n", setting.factory);
        let read: toml::Value = toml::from_str(&one).unwrap_or_else(|e| {
            panic!(
                "{} 的出廠值 {} 讀不出來：{e}",
                setting.path(),
                setting.factory
            )
        });
        let v = read.get("v").expect("v");
        let fits = match setting.kind {
            Kind::Tick => v.is_bool(),
            Kind::Count { .. } => v.is_integer(),
            Kind::Columns { .. } => v
                .as_array()
                .is_some_and(|a| a.iter().all(toml::Value::is_integer)),
            Kind::Pick(_) | Kind::PickOr(_) | Kind::Text | Kind::Colour => v.is_str(),
            Kind::Page => v.is_table(),
        };
        assert!(
            fits,
            "{} 說自己是 {:?}，而出廠值 {} 讀出來是 {}",
            setting.path(),
            setting.kind,
            setting.factory,
            v.type_str()
        );
        // 幾選一的出廠值還得真的在那張選項單子上。
        if let Kind::Pick(choices) = setting.kind {
            let word = v.as_str().unwrap_or_default();
            assert!(
                choices.iter().any(|c| c.word == word),
                "{} 的出廠值 {word:?} 不在選項裏：{:?}",
                setting.path(),
                choices.iter().map(|c| c.word).collect::<Vec<_>>()
            );
        }
    }
}

/// **每一個撥得到的主題都真的建得出來**。
///
/// 面板那一圈是一張手抄的名單（`THEME_NAMES`），而真正認得主題的是
/// `ThemeConfig::named`。抄錯一個字，面板撥過去就是一個不存在的主題名寫進
/// `config.toml`，而顏色一聲不吭地回落到出廠那一套。
///
/// Warning: **反方向查不了。** `named` 是一串 `match` 的臂，列舉不出來，所以
/// 「config 多了一套主題而面板没跟上」這一半没有閘——加主題的時候兩處一起改。
#[test]
fn every_theme_the_panel_can_turn_to_is_one_the_editor_knows() {
    let mut missing = Vec::new();
    for setting in yumete_config::settings_ui::SETTINGS {
        let (yumete_config::settings_ui::Kind::Pick(choices)
        | yumete_config::settings_ui::Kind::PickOr(choices)) = setting.kind
        else {
            continue;
        };
        if (setting.table, setting.key) != ("theme", "name") {
            continue;
        }
        for choice in choices {
            match yumete_config::ThemeConfig::named(choice.word) {
                // **而且撥出去的是正名，不是別名。** `heibai` 也開得出黑白，可
                // 寫進檔裏的該是 `bw`——面板下次讀它纔對得上這一圈。
                Some(theme) if theme.name == choice.word => {}
                Some(theme) => missing.push(format!(
                    "「{}」是別名，正名是「{}」",
                    choice.word, theme.name
                )),
                None => missing.push(format!("「{}」不是任何主題", choice.word)),
            }
        }
    }
    assert!(
        missing.is_empty(),
        "設置面板撥得到這些主題，而編輯器建不出來：\n{}",
        missing.join("\n")
    );
}

/// **每一行聲明的數域，配置那一頭也要攔得住**。
///
/// 域寫在 `Kind::Count` 上，面板照它畫、照它停；`into_config` 要是另手寫一遍，
/// `indent_width` 從配置檔進來就只有 `.max(1)`——`999` 靜靜收下，一下 `>` 把
/// 正文推到第 1008 欄推出屏幕，而同一個數從 `:indent-width` 打進去是拒的。
/// `tab_width`、`wheel_step` 的上界與 `scrolloff` 的整個域也一樣。
#[test]
fn every_count_the_panel_declares_is_held_coming_in() {
    use yumete_config::settings_ui::{Kind, SETTINGS};
    let mut loose = Vec::new();
    for one in SETTINGS {
        let Kind::Count {
            low, high, zero, ..
        } = one.kind
        else {
            continue;
        };
        for (what, value) in [("上界", high + 1), ("下界", low.saturating_sub(1))] {
            // `0` 另有意思的那幾項，`low - 1` 就是那個 `0`，它是合法的。
            if what == "下界" && (value == 0 && zero.is_some() || low == 0) {
                continue;
            }
            let source = format!("[{}]\n{} = {value}\n", one.table, one.key);
            let (_, problems) = yumete_config::Config::from_toml_saying(&source);
            if !problems.iter().any(|p| p.contains(one.key)) {
                loose.push(format!(
                    "[{}] {} 聲明的是 {low}–{high}，而 {value} 靜靜收下了（{what}）",
                    one.table, one.key
                ));
            }
        }
    }
    assert!(
        loose.is_empty(),
        "面板聲明的域，配置那一頭没攔住：\n{}",
        loose.join("\n")
    );
}

/// **`[ghost_text]` read in**: each key lands, the pause is held to its
/// range and said, a server not known is said, and a config without the
/// table is the factory one.
#[test]
fn the_ghost_text_table_reads_in() {
    use yumete_config::{Config, GhostServer, GhostTextConfig};
    assert_eq!(nothing_said().ghost_text, GhostTextConfig::default());
    assert_eq!(
        GhostTextConfig::default(),
        GhostTextConfig {
            on: false,
            server: GhostServer::Llama,
            endpoint: "http://127.0.0.1:8080".to_string(),
            model: String::new(),
            pause: 500,
            infill: false,
        }
    );
    let read = Config::from_toml(
        "[ghost_text]\non = true\nserver = \"ollama\"\n\
         endpoint = \" http://localhost:11434 \"\nmodel = \" base \"\n\
         pause = 800\ninfill = true\n",
    );
    assert_eq!(
        read.ghost_text,
        GhostTextConfig {
            on: true,
            server: GhostServer::Ollama,
            endpoint: "http://localhost:11434".to_string(),
            model: "base".to_string(),
            pause: 800,
            infill: true,
        }
    );
    let (held, said) = Config::from_toml_saying("[ghost_text]\npause = 20\n");
    assert_eq!(held.ghost_text.pause, 100);
    assert!(said.iter().any(|s| s.contains("pause")), "{said:?}");
    let (held, said) = Config::from_toml_saying("[ghost_text]\nserver = \"vllm\"\n");
    assert_eq!(held.ghost_text.server, GhostServer::Llama);
    assert!(said.iter().any(|s| s.contains("server")), "{said:?}");
}
