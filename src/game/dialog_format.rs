//! What a dialog has to look like (vanilla's `Dialog.DIRECT_CODEC` and what it is made of),
//! as tables for `codec::read`.

use super::codec::{C, C::*, D, F, F::*, Read, by, read, read_fields, string};
use super::component_format::{CLICK_FIELDS, TEMPLATE, TEXT};
use crate::command::snbt::java_float;
use crate::nbt::{Compound, Tag};

/// A dialog that is written out.
pub fn dialog(t: &Tag) -> Read {
    read(&DIALOG, t)
}

const OWN: C = C::Own(dialog);
const WIDTH: C = IntIn(1, 1024);
const COLUMNS: F = Or("columns", Positive, D::Int(2));

const DIALOG: C = By("type", &Named("dialog_type"), |kind| match kind {
    "notice" => &[COMMON, Or("action", BUTTON, D::Tag(ok_button))],
    "confirmation" => &[COMMON, Must("yes", BUTTON), Must("no", BUTTON)],
    "multi_action" => &[COMMON, Must("actions", NonEmpty(&List(&BUTTON))), May("exit_action", BUTTON), COLUMNS],
    "server_links" => &[COMMON, May("exit_action", BUTTON), COLUMNS, Or("button_width", WIDTH, D::Int(150))],
    _ => &[COMMON, Must("dialogs", SetOf("dialog", &Holder("dialog", &OWN))), May("exit_action", BUTTON), COLUMNS, Or("button_width", WIDTH, D::Int(150))],
});

/// What every kind of dialog has.
const COMMON: F = F::Own(|c| {
    const FIELDS: &[F] = &[
        Must("title", TEXT),
        May("external_title", TEXT),
        Or("can_close_with_escape", Bool, D::Bool(true)),
        Or("pause", Bool, D::Bool(true)),
        Or("after_action", Enum(&["close", "none", "wait_for_response"]), D::Str("close")),
        Or("body", Compact(&List(&BODY), &BODY), D::Nothing),
        Or("inputs", List(&INPUT), D::Nothing),
    ];
    read_fields(FIELDS, c).then(|c| {
        if c.get("pause").is_none() && c.get("after_action").and_then(Tag::as_str) == Some("none") {
            return Read::fail("Dialogs that pause the game must use after_action values that unpause it after user action!");
        }
        Read::ok(c)
    })
});

fn ok_button() -> Tag {
    let mut label = Compound::new();
    label.insert("translate", Tag::String("gui.ok".into()));
    let mut c = Compound::new();
    c.insert("label", Tag::Compound(label));
    Tag::Compound(c)
}

const BUTTON: C = Rec(&[Must("label", TEXT), May("tooltip", TEXT), Or("width", WIDTH, D::Int(150)), May("action", ACTION)]);

const ACTION: C = By("type", &Named("dialog_action_type"), |kind| match kind {
    "dynamic/run_command" => &[Must("template", C::Own(|t| string(t).then(macro_text)))],
    "dynamic/custom" => &[Must("id", Id), May("additions", C::Own(super::component_format::compound))],
    click => CLICK_FIELDS(click),
});

/// `ParsedTemplate`: a text with `$(name)`s in it.
fn macro_text(s: String) -> Read {
    match super::sim::macro_template(&s) {
        Ok(_) => Read::ok(Tag::String(s)),
        Err(e) => Read::fail(format!("Failed to parse template {s}: {e}")),
    }
}

const MESSAGE: &[F] = &[Must("contents", TEXT), Or("width", WIDTH, D::Int(200))];
const DESCRIPTION: C = Either(
    &Rec(MESSAGE),
    &Then(&TEXT, |t| {
        let mut c = Compound::new();
        c.insert("contents", t);
        Read::ok(Tag::Compound(c))
    }),
);
const BODY: C = By("type", &Named("dialog_body_type"), |kind| match kind {
    "plain_message" => MESSAGE,
    _ => &[
        Must("item", TEMPLATE),
        May("description", DESCRIPTION),
        Or("show_decorations", Bool, D::Bool(true)),
        Or("show_tooltip", Bool, D::Bool(true)),
        Or("width", IntIn(1, 256), D::Int(16)),
        Or("height", IntIn(1, 256), D::Int(16)),
    ],
});

const INPUT: C = Rec(&[
    Must(
        "key",
        Then(&Str, |t| {
            let s = t.as_str().unwrap_or_default();
            if s.chars().all(|c| c.is_alphanumeric() || c == '_') { Read::ok(t) } else { Read::fail(format!("{s} is not a valid input name")) }
        }),
    ),
    F::Own(|c| by("type", &Named("input_control_type"), input, c)),
]);

const SHOWN: F = Or("label_visible", Bool, D::Bool(true));

fn input(kind: &str) -> &'static [F] {
    match kind {
        "boolean" => &[Must("label", TEXT), Or("initial", Bool, D::Bool(false)), Or("on_true", Str, D::Str("true")), Or("on_false", Str, D::Str("false"))],
        "number_range" => &[Or("width", WIDTH, D::Int(200)), Must("label", TEXT), Or("label_format", Str, D::Str("options.generic_value")), F::Own(range)],
        "single_option" => &[F::Own(options)],
        _ => &[F::Own(typed)],
    }
}

fn range(c: &Compound) -> Read<Compound> {
    read_fields(&[Must("start", Float), Must("end", Float), May("initial", Float), May("step", PositiveF)], c).then(|c| {
        let number = |k| c.get(k).and_then(Tag::as_f64);
        if let (Some(at), Some(a), Some(b)) = (number("initial"), number("start"), number("end")) {
            let (min, max) = (a.min(b), a.max(b));
            if at < min || at > max {
                let [at, min, max] = [at, min, max].map(|v| java_float(v, false));
                return Read::fail(format!("Initial value {at} is outside of range [{min}, {max}]"));
            }
        }
        Read::ok(c)
    })
}

fn options(c: &Compound) -> Read<Compound> {
    const OPTION: C = Either(
        &Rec(&[Must("id", Str), May("display", TEXT), Or("initial", Bool, D::Bool(false))]),
        &Then(&Str, |t| {
            let mut c = Compound::new();
            c.insert("id", t);
            Read::ok(Tag::Compound(c))
        }),
    );
    read_fields(&[Or("width", WIDTH, D::Int(200)), Must("options", NonEmpty(&List(&OPTION))), Must("label", TEXT), SHOWN], c).then(|c| {
        let chosen = |o: &&Tag| matches!(o, Tag::Compound(o) if o.get("initial").is_some());
        let several = c.get("options").and_then(Tag::as_list).is_some_and(|l| l.iter().filter(chosen).count() > 1);
        if several { Read::fail("Multiple initial values") } else { Read::ok(c) }
    })
}

fn typed(c: &Compound) -> Read<Compound> {
    const LINES: C = Rec(&[May("max_lines", Positive), May("height", IntIn(1, 512))]);
    let fields = &[
        Or("width", WIDTH, D::Int(200)),
        Must("label", TEXT),
        SHOWN,
        Or("initial", Str, D::Str("")),
        Or("max_length", Positive, D::Int(32)),
        May("multiline", LINES),
    ];
    read_fields(fields, c).then(|c| {
        let typed = c.get("initial").and_then(Tag::as_str).map_or(0, |s| s.encode_utf16().count());
        if typed as i64 > c.int("max_length").unwrap_or(32) { Read::fail("Default text length exceeds allowed size") } else { Read::ok(c) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::snbt::{parse_str, to_snbt};

    #[test]
    fn dialogs_are_read_like_vanilla() {
        let said = |s: &str| match dialog(&parse_str(s).unwrap()).result() {
            Ok(t) => to_snbt(&t),
            Err(e) => e,
        };
        assert_eq!(said("{type:notice,title:hi,pause:1b,columns:3}"), "{title:\"hi\",type:\"minecraft:notice\"}");
        assert_eq!(said("{type:notice,title:hi,after_action:none}"), "Dialogs that pause the game must use after_action values that unpause it after user action!");
        assert_eq!(said("{type:nope,title:hi}"), "Unknown registry key in ResourceKey[minecraft:root / minecraft:dialog_type]: minecraft:nope");
        assert_eq!(said("{type:multi_action,title:hi,actions:[]}"), "List must have contents");
        assert_eq!(
            said("{type:notice,title:hi,inputs:[{type:number_range,key:a,label:b,start:1,end:3,initial:5}]}"),
            "Initial value 5.0 is outside of range [1.0, 3.0]"
        );
        assert_eq!(
            said("{type:notice,title:hi,action:{label:go,action:{type:'dynamic/run_command',template:'say hi'}}}"),
            "Failed to parse template say hi: No variables in macro"
        );
        let file = serde_json::json!({"type": "notice", "title": "hi", "action": {"label": "go", "action": {"type": "dynamic/custom", "id": "a:b", "additions": {"n": 1000, "x": 1.5, "l": [2]}}}});
        let read = super::super::codec::of_json(|| dialog(&super::super::predicate::json_tag(&file))).result().unwrap();
        assert!(to_snbt(&read).contains("additions:{l:[2b],n:1000s,x:1.5f}"), "{}", to_snbt(&read));
        assert_eq!(said("{type:notice,title:hi,body:[{type:plain_message,contents:a}]}"), "{body:{contents:\"a\",type:\"minecraft:plain_message\"},title:\"hi\",type:\"minecraft:notice\"}");
    }
}
