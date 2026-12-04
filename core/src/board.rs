//! The board of the fronts (the Panorama do todo). A front is a piece of work a sector's chief says
//! is open, with a live session or none: the chief writes each of its sector's fronts (where it is,
//! what moved today, what is next, what is his and the numbers, each with its source and the time
//! it was read), and argosd keeps the board and stamps when each sector's was written. The window
//! draws it with the live part on top: each named session's last Estado line, and whether each of
//! his requests is still open.
//!
//! - Only the profile's central writes any sector, and a chief only its own (`may_write`).
//! - A board that does not read is refused whole, with a sentence that names the field: a typo
//!   never vanishes silently (`parse`).
//! - A request is gone only when the window read the open ones: a read that failed says nothing is
//!   gone (`view`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::company::{self, Company, Line};

/// The fronts one sector's board holds.
pub const FRONTS_MAX: usize = 20;
/// The longest title of a front.
pub const TITLE_MAX: usize = 120;
/// The longest sentence (where it is, an item of what moved, what is next, an item of his).
pub const SENTENCE_MAX: usize = 300;
/// What moved today, in items.
pub const MOVED_MAX: usize = 3;
/// His items on one front.
pub const HIS_MAX: usize = 8;
/// The sessions that hold one front.
pub const SESSIONS_MAX: usize = 6;
/// The numbers of one front.
pub const NUMBERS_MAX: usize = 8;
/// A number's value ("R$ 106,96").
pub const VALUE_MAX: usize = 40;
/// A number's label.
pub const LABEL_MAX: usize = 120;
/// Where a number came from.
pub const SOURCE_MAX: usize = 160;

/// Anyone but the central and the sector's chief.
pub const ONLY_CENTRAL_AND_CHIEF: &str = "Só a central e o chefe do setor escrevem o quadro dele.";
/// A sector the profile's company does not have.
pub const NO_SECTOR: &str = "Esse setor não existe na empresa deste perfil.";
/// A profile with no company.
pub const NO_COMPANY: &str = "Este perfil não tem empresa.";
/// What the tool gave is not a list of fronts.
pub const NOT_A_LIST: &str = "O quadro é uma lista de frentes.";

/// One of his items on a front: what he does or decides, and the request's id when there is one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct His {
    #[serde(rename = "texto")]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

/// A number, copied from its owner with the time it was read there: never one the chief computed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Number {
    #[serde(rename = "valor")]
    pub value: String,
    #[serde(rename = "rotulo")]
    pub label: String,
    #[serde(rename = "fonte")]
    pub source: String,
    /// `dd/mm hh:mm`.
    #[serde(rename = "lido")]
    pub read: String,
}

/// One front, as the chief writes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Front {
    pub id: String,
    #[serde(rename = "titulo")]
    pub title: String,
    #[serde(rename = "onde")]
    pub at: String,
    #[serde(rename = "andou", default)]
    pub moved: Vec<String>,
    #[serde(rename = "proximo", default)]
    pub next: String,
    /// Where it is and what comes, in one short line for the Hoje (`SHORT_MAX`): the chief writes
    /// it; without it, the Hoje cuts `proximo`.
    #[serde(rename = "curto", default, skip_serializing_if = "String::is_empty")]
    pub short: String,
    #[serde(rename = "dele", default)]
    pub his: Vec<His>,
    #[serde(rename = "sessoes", default)]
    pub sessions: Vec<String>,
    #[serde(rename = "numeros", default)]
    pub numbers: Vec<Number>,
}

/// One sector's board: its fronts, when argosd stamped them and the name of who wrote them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sheet {
    pub at: i64,
    pub by: String,
    pub fronts: Vec<Front>,
    /// When each front's last `andou` changed, by front id: argosd's stamp (`moved_at`), never the
    /// chief's. A board written before the stamp has none.
    #[serde(
        rename = "andou_em",
        default,
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub moved_at: BTreeMap<String, i64>,
}

/// The whole board, by profile and then by sector.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Board {
    pub profiles: BTreeMap<String, BTreeMap<String, Sheet>>,
}

impl Board {
    pub fn from_json(text: &str) -> Result<Board, String> {
        serde_json::from_str(text).map_err(|e| e.to_string())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Puts `sector`'s board of `profile`, written by `by` at `at`, in place of the one before.
    pub fn set(&mut self, profile: &str, sector: &str, sheet: Sheet) {
        self.profiles
            .entry(profile.to_string())
            .or_default()
            .insert(sector.to_string(), sheet);
    }
}

/// When each front's last `andou` changed, for the sheet that replaces `before`: a front whose last
/// `andou` is the one `before` held keeps its time (the old sheet's own when it had no stamp); a new
/// front, or one whose last `andou` is new, moved `now`. A front with no `andou` has no time.
pub fn moved_at(before: Option<&Sheet>, fronts: &[Front], now: i64) -> BTreeMap<String, i64> {
    fronts
        .iter()
        .filter_map(|f| {
            let last = f.moved.last()?;
            let kept = before.and_then(|b| {
                b.fronts
                    .iter()
                    .find(|p| p.id == f.id && p.moved.last() == Some(last))
                    .map(|p| b.moved_at.get(&p.id).copied().unwrap_or(b.at))
            });
            Some((f.id.clone(), kept.unwrap_or(now)))
        })
        .collect()
}

/// The fields a front may have, as the chief writes them.
const FRONT_FIELDS: &[&str] = &[
    "id", "titulo", "onde", "andou", "proximo", "curto", "dele", "sessoes", "numeros",
];

/// The longest `curto`: one line of the Hoje's narrow column.
pub const SHORT_MAX: usize = 70;

/// The fronts in `value`, each checked against the limits; the first refusal is a sentence that
/// names the front and the field.
pub fn parse(value: &Value) -> Result<Vec<Front>, String> {
    let Value::Array(items) = value else {
        return Err(NOT_A_LIST.into());
    };
    if items.len() > FRONTS_MAX {
        return Err(format!(
            "O quadro de um setor leva até {FRONTS_MAX} frentes."
        ));
    }
    let mut fronts: Vec<Front> = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let name = item
            .get("id")
            .and_then(Value::as_str)
            .map(|id| format!("a frente {id}"))
            .unwrap_or_else(|| format!("a frente {}", i + 1));
        let Value::Object(fields) = item else {
            return Err(cap(&format!("{name} não é um objeto.")));
        };
        if let Some(unknown) = fields.keys().find(|k| !FRONT_FIELDS.contains(&k.as_str())) {
            return Err(cap(&format!(
                "{name} tem um campo que o quadro não conhece: {unknown}."
            )));
        }
        let front: Front = serde_json::from_value(item.clone())
            .map_err(|e| cap(&format!("{name} não lê: {e}.")))?;
        check(&front)?;
        if fronts.iter().any(|f| f.id == front.id) {
            return Err(format!("O id {} aparece em duas frentes.", front.id));
        }
        fronts.push(front);
    }
    Ok(fronts)
}

fn cap(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// A text of one line, with no control character, of `min..=max` characters.
fn sentence(front: &str, field: &str, text: &str, min: usize, max: usize) -> Result<(), String> {
    let n = text.chars().count();
    if text.chars().any(char::is_control) {
        return Err(format!(
            "O campo {field} da frente {front} tem uma quebra de linha ou um caractere de controle."
        ));
    }
    if n < min || text.trim().chars().count() < min {
        return Err(format!("O campo {field} da frente {front} está vazio."));
    }
    if n > max {
        return Err(format!(
            "O campo {field} da frente {front} passa de {max} caracteres."
        ));
    }
    Ok(())
}

fn is_id(id: &str) -> bool {
    (1..=40).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A request's id as the lists show it: 8 to 16 lowercase hexadecimal characters.
fn is_request_id(id: &str) -> bool {
    (8..=16).contains(&id.len()) && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `dd/mm hh:mm`.
fn is_read_time(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() == 11
        && b[2] == b'/'
        && b[5] == b' '
        && b[8] == b':'
        && [0, 1, 3, 4, 6, 7, 9, 10]
            .iter()
            .all(|&i| b[i].is_ascii_digit())
}

fn check(f: &Front) -> Result<(), String> {
    if !is_id(&f.id) {
        return Err(format!(
            "O id da frente {} segue a regra dos nomes: letras minúsculas, números e hífen, até 40.",
            f.id
        ));
    }
    let id = f.id.as_str();
    sentence(id, "titulo", &f.title, 1, TITLE_MAX)?;
    sentence(id, "onde", &f.at, 1, SENTENCE_MAX)?;
    if f.moved.len() > MOVED_MAX {
        return Err(format!(
            "O campo andou da frente {id} leva até {MOVED_MAX} itens."
        ));
    }
    for m in &f.moved {
        sentence(id, "andou", m, 1, SENTENCE_MAX)?;
    }
    sentence(id, "proximo", &f.next, 0, SENTENCE_MAX)?;
    sentence(id, "curto", &f.short, 0, SHORT_MAX)?;
    if f.his.len() > HIS_MAX {
        return Err(format!(
            "O campo dele da frente {id} leva até {HIS_MAX} itens."
        ));
    }
    for h in &f.his {
        sentence(id, "dele", &h.text, 1, SENTENCE_MAX)?;
        if let Some(rid) = &h.id
            && !is_request_id(rid)
        {
            return Err(format!(
                "O id de pedido {rid} da frente {id} não é de um pedido: de 8 a 16 caracteres hexadecimais minúsculos."
            ));
        }
    }
    if f.sessions.len() > SESSIONS_MAX {
        return Err(format!(
            "O campo sessoes da frente {id} leva até {SESSIONS_MAX} sessões."
        ));
    }
    if let Some(bad) = f.sessions.iter().find(|s| !is_id(s)) {
        return Err(format!(
            "A sessão {bad} da frente {id} não é um nome de sessão."
        ));
    }
    if f.numbers.len() > NUMBERS_MAX {
        return Err(format!(
            "O campo numeros da frente {id} leva até {NUMBERS_MAX} números."
        ));
    }
    for n in &f.numbers {
        sentence(id, "valor", &n.value, 1, VALUE_MAX)?;
        sentence(id, "rotulo", &n.label, 1, LABEL_MAX)?;
        sentence(id, "fonte", &n.source, 1, SOURCE_MAX)?;
        if !is_read_time(&n.read) {
            return Err(format!(
                "O lido de um número da frente {id} vai como dd/mm hh:mm, a hora em que a fonte foi lida."
            ));
        }
    }
    Ok(())
}

/// Whether `asker` may write `sector`'s board in `company`: the central any sector, a chief only
/// its own.
pub fn may_write(
    company: Option<&Company>,
    asker: &company::Asker<'_>,
    sector: &str,
) -> Result<(), String> {
    let company = company.ok_or(NO_COMPANY)?;
    if !company.sectors.iter().any(|s| s.id == sector) {
        return Err(NO_SECTOR.into());
    }
    if asker.central || company::chief_of(company, asker.name).is_some_and(|s| s.id == sector) {
        Ok(())
    } else {
        Err(ONLY_CENTRAL_AND_CHIEF.into())
    }
}

/// A row of the profile, as the board's view needs it.
#[derive(Debug, Clone, Copy)]
pub struct Live<'a> {
    pub name: &'a str,
    pub open: bool,
    pub line: Option<&'a Line>,
}

/// A session's last Estado line, for the block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineView {
    pub word: String,
    pub front: Option<String>,
    pub next: Option<String>,
    pub wait: Option<String>,
    /// "há 7 min".
    pub age: String,
}

/// A session a front names, as it is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionView {
    pub name: String,
    /// `open`, `closed` or `gone` (not on the rail).
    pub place: String,
    pub line: Option<LineView>,
}

/// One of his items, with whether the request is still open: None when the window did not read
/// the open requests, or the item has no id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HisView {
    pub text: String,
    pub id: Option<String>,
    pub open: Option<bool>,
}

/// One front, as the window draws it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrontView {
    pub id: String,
    pub title: String,
    pub at: String,
    pub moved: Vec<String>,
    pub next: String,
    pub his: Vec<HisView>,
    pub sessions: Vec<SessionView>,
    pub numbers: Vec<NumberView>,
}

/// One number, as the window draws it: the words of the wire are the view's, never the chief's
/// (`Number` is stored with his `valor`, `rotulo`, `fonte` and `lido`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NumberView {
    pub value: String,
    pub label: String,
    pub source: String,
    /// `dd/mm hh:mm`.
    pub read: String,
}

/// One sector's board, as the window draws it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectorView {
    pub id: String,
    pub label: String,
    /// Who wrote it, by name, and how long ago ("há 2 h").
    pub by: String,
    pub age: String,
    pub fronts: Vec<FrontView>,
}

/// The board of one profile, as the window draws it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardView {
    pub sectors: Vec<SectorView>,
}

/// The board of one profile joined with the live rail: the sectors in the company's order (a
/// sector no chief wrote is left out), and in each the fronts with something of his still open
/// first. `open` holds the open requests' ids the window read, or None when it read none.
pub fn view(
    company: &Company,
    sheets: Option<&BTreeMap<String, Sheet>>,
    rows: &[Live<'_>],
    open: Option<&[String]>,
    now: i64,
) -> BoardView {
    let Some(sheets) = sheets else {
        return BoardView::default();
    };
    let sectors = company
        .sectors
        .iter()
        .filter_map(|sector| {
            let sheet = sheets.get(&sector.id)?;
            let mut fronts: Vec<FrontView> = sheet
                .fronts
                .iter()
                .map(|f| front_view(f, rows, open, now))
                .collect();
            // Stable: the chief's order within each group.
            fronts.sort_by_key(|f| !f.his.iter().any(|h| h.open != Some(false)));
            Some(SectorView {
                id: sector.id.clone(),
                label: sector.label.clone(),
                by: sheet.by.clone(),
                age: crate::list::ago(now - sheet.at),
                fronts,
            })
        })
        .collect();
    BoardView { sectors }
}

fn front_view(f: &Front, rows: &[Live<'_>], open: Option<&[String]>, now: i64) -> FrontView {
    let sessions = f
        .sessions
        .iter()
        .map(|name| match rows.iter().find(|r| r.name == name) {
            Some(r) => SessionView {
                name: name.clone(),
                place: if r.open { "open" } else { "closed" }.into(),
                line: r.line.map(|l| LineView {
                    word: l.word.clone(),
                    front: l.front.clone(),
                    next: l.next.clone(),
                    wait: l.wait.clone(),
                    age: crate::list::ago(now - l.at),
                }),
            },
            None => SessionView {
                name: name.clone(),
                place: "gone".into(),
                line: None,
            },
        })
        .collect();
    let his = f
        .his
        .iter()
        .map(|h| HisView {
            text: h.text.clone(),
            id: h.id.clone(),
            open: match (&h.id, open) {
                (Some(id), Some(open)) => Some(open.iter().any(|o| o.starts_with(id.as_str()))),
                _ => None,
            },
        })
        .collect();
    FrontView {
        id: f.id.clone(),
        title: f.title.clone(),
        at: f.at.clone(),
        moved: f.moved.clone(),
        next: f.next.clone(),
        his,
        sessions,
        numbers: f
            .numbers
            .iter()
            .map(|n| NumberView {
                value: n.value.clone(),
                label: n.label.clone(),
                source: n.source.clone(),
                read: n.read.clone(),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const COMPANY: &str = r#"{
      "perfil-inventado": {
        "setores": [
          {"id": "loja", "rotulo": "A loja", "pastas": ["/r/apps/loja"],
           "postos": [{"nome": "loja-chefe", "cargo": "chefe"}, {"nome": "loja-codigo", "cargo": "codigo"}]},
          {"id": "base", "rotulo": "A base", "pastas": ["/r/infra"],
           "postos": [{"nome": "base-chefe", "cargo": "chefe"}]}
        ]
      }
    }"#;

    fn company() -> Company {
        company::from_json(COMPANY, "perfil-inventado")
            .unwrap()
            .unwrap()
    }

    fn full() -> Value {
        json!({
            "id": "vitrine",
            "titulo": "A vitrine nova",
            "onde": "A vitrine está pronta e espera o ok.",
            "andou": ["O teste entrou às 10:00."],
            "proximo": "Ler o teste às 18:00.",
            "dele": [{"texto": "Decidir a cor.", "id": "abcdef12"}, {"texto": "Olhar a tela."}],
            "sessoes": ["loja-codigo"],
            "numeros": [{"valor": "R$ 12,50", "rotulo": "gasto hoje", "fonte": "o painel inventado", "lido": "29/11 13:21"}]
        })
    }

    fn with(field: &str, value: Value) -> Value {
        let mut f = full();
        f[field] = value;
        json!([f])
    }

    #[test]
    fn a_full_front_parses() {
        let fronts = parse(&json!([full()])).unwrap();
        assert_eq!(fronts.len(), 1);
        let f = &fronts[0];
        assert_eq!(f.title, "A vitrine nova");
        assert_eq!(f.his[0].id.as_deref(), Some("abcdef12"));
        assert_eq!(f.his[1].id, None);
        assert_eq!(f.numbers[0].read, "29/11 13:21");
    }

    #[test]
    fn a_front_with_only_its_three_fields_parses() {
        let fronts = parse(&json!([{"id": "x", "titulo": "X", "onde": "Parada."}])).unwrap();
        assert!(fronts[0].moved.is_empty() && fronts[0].next.is_empty());
    }

    #[test]
    fn not_a_list_is_refused() {
        assert_eq!(parse(&json!({"id": "x"})), Err(NOT_A_LIST.into()));
    }

    #[test]
    fn an_unknown_field_is_refused_by_name() {
        let mut f = full();
        f["ondee"] = json!("typo");
        assert_eq!(
            parse(&json!([f])),
            Err("A frente vitrine tem um campo que o quadro não conhece: ondee.".into())
        );
    }

    #[test]
    fn an_unknown_field_inside_a_number_is_refused() {
        let r = parse(&with(
            "numeros",
            json!([{"valor": "1", "rotulo": "r", "fonte": "f", "lido": "29/11 13:21", "x": 1}]),
        ));
        assert!(r.unwrap_err().starts_with("A frente vitrine não lê:"));
    }

    #[test]
    fn a_short_line_for_the_hoje_is_kept_and_held_to_one_line_of_seventy() {
        let f = &parse(&with("curto", json!("fotos no ar → o ok dele"))).unwrap()[0];
        assert_eq!(f.short, "fotos no ar → o ok dele");
        assert_eq!(parse(&json!([full()])).unwrap()[0].short, "");
        let long = "x".repeat(SHORT_MAX + 1);
        assert_eq!(
            parse(&with("curto", json!(long))).unwrap_err(),
            "O campo curto da frente vitrine passa de 70 caracteres."
        );
        assert!(
            parse(&with("curto", json!("uma\nduas")))
                .unwrap_err()
                .contains("quebra de linha")
        );
    }

    #[test]
    fn a_missing_title_is_refused() {
        let r = parse(&json!([{"id": "x", "onde": "Parada."}]));
        assert!(r.unwrap_err().starts_with("A frente x não lê:"));
    }

    #[test]
    fn each_limit_refuses_with_its_sentence() {
        let long = |n: usize| "a".repeat(n);
        let cases: Vec<(Value, String)> = vec![
            (
                with("titulo", json!(long(TITLE_MAX + 1))),
                "O campo titulo da frente vitrine passa de 120 caracteres.".into(),
            ),
            (
                with("onde", json!(long(SENTENCE_MAX + 1))),
                "O campo onde da frente vitrine passa de 300 caracteres.".into(),
            ),
            (
                with("onde", json!("  ")),
                "O campo onde da frente vitrine está vazio.".into(),
            ),
            (
                with("onde", json!("uma\nduas")),
                "O campo onde da frente vitrine tem uma quebra de linha ou um caractere de controle.".into(),
            ),
            (
                with("andou", json!(["a", "b", "c", "d"])),
                "O campo andou da frente vitrine leva até 3 itens.".into(),
            ),
            (
                with("dele", json!([{"texto": "x", "id": "XYZ"}])),
                "O id de pedido XYZ da frente vitrine não é de um pedido: de 8 a 16 caracteres hexadecimais minúsculos.".into(),
            ),
            (
                with("sessoes", json!(["Com Espaco"])),
                "A sessão Com Espaco da frente vitrine não é um nome de sessão.".into(),
            ),
            (
                with(
                    "numeros",
                    json!([{"valor": "1", "rotulo": "r", "fonte": "f", "lido": "13:21"}]),
                ),
                "O lido de um número da frente vitrine vai como dd/mm hh:mm, a hora em que a fonte foi lida.".into(),
            ),
            (
                with(
                    "numeros",
                    json!([{"valor": long(VALUE_MAX + 1), "rotulo": "r", "fonte": "f", "lido": "29/11 13:21"}]),
                ),
                "O campo valor da frente vitrine passa de 40 caracteres.".into(),
            ),
        ];
        for (value, said) in cases {
            assert_eq!(parse(&value), Err(said.clone()), "{said}");
        }
    }

    #[test]
    fn a_bad_front_id_is_refused() {
        let r = parse(&json!([{"id": "Vitrine Nova", "titulo": "X", "onde": "Y"}]));
        assert!(r.unwrap_err().contains("segue a regra dos nomes"));
    }

    #[test]
    fn a_duplicate_id_is_refused() {
        assert_eq!(
            parse(&json!([full(), full()])),
            Err("O id vitrine aparece em duas frentes.".into())
        );
    }

    #[test]
    fn too_many_fronts_are_refused() {
        let many: Vec<Value> = (0..=FRONTS_MAX)
            .map(|i| json!({"id": format!("f{i}"), "titulo": "X", "onde": "Y"}))
            .collect();
        assert_eq!(
            parse(&Value::Array(many)),
            Err("O quadro de um setor leva até 20 frentes.".into())
        );
    }

    fn asker(central: bool, name: &str) -> company::Asker<'_> {
        company::Asker { central, name }
    }

    #[test]
    fn the_central_writes_any_sector() {
        let c = company();
        for sector in ["loja", "base"] {
            assert_eq!(may_write(Some(&c), &asker(true, "central"), sector), Ok(()));
        }
    }

    #[test]
    fn a_chief_writes_only_its_own_sector() {
        let c = company();
        assert_eq!(
            may_write(Some(&c), &asker(false, "loja-chefe"), "loja"),
            Ok(())
        );
        assert_eq!(
            may_write(Some(&c), &asker(false, "loja-chefe"), "base"),
            Err(ONLY_CENTRAL_AND_CHIEF.into())
        );
        assert_eq!(
            may_write(Some(&c), &asker(false, "loja-codigo"), "loja"),
            Err(ONLY_CENTRAL_AND_CHIEF.into())
        );
        assert_eq!(
            may_write(Some(&c), &asker(false, "outra"), "loja"),
            Err(ONLY_CENTRAL_AND_CHIEF.into())
        );
    }

    #[test]
    fn a_missing_sector_or_company_is_refused() {
        let c = company();
        assert_eq!(
            may_write(Some(&c), &asker(true, "central"), "nenhum"),
            Err(NO_SECTOR.into())
        );
        assert_eq!(
            may_write(None, &asker(true, "central"), "loja"),
            Err(NO_COMPANY.into())
        );
    }

    #[test]
    fn the_board_round_trips() {
        let mut b = Board::default();
        b.set(
            "perfil-inventado",
            "loja",
            Sheet {
                at: 100,
                by: "loja-chefe".into(),
                fronts: parse(&json!([full()])).unwrap(),
                moved_at: BTreeMap::new(),
            },
        );
        assert_eq!(Board::from_json(&b.to_json()), Ok(b));
        assert!(Board::from_json("{\"profiles\": {}, \"x\": 1}").is_err());
    }

    fn sheet(fronts: Value, at: i64) -> Sheet {
        Sheet {
            at,
            by: "loja-chefe".into(),
            fronts: parse(&fronts).unwrap(),
            moved_at: BTreeMap::new(),
        }
    }

    fn line(word: &str, at: i64) -> Line {
        Line {
            word: word.into(),
            front: Some("a vitrine".into()),
            next: Some("ler o teste".into()),
            wait: None,
            at,
            conversation: None,
            ..Line::default()
        }
    }

    #[test]
    fn the_view_orders_sectors_as_the_company_and_leaves_out_an_unwritten_one() {
        let mut sheets = BTreeMap::new();
        sheets.insert(
            "base".to_string(),
            sheet(json!([{"id": "b", "titulo": "B", "onde": "Y"}]), 0),
        );
        sheets.insert("loja".to_string(), sheet(json!([full()]), 0));
        let v = view(&company(), Some(&sheets), &[], None, 7200);
        let ids: Vec<&str> = v.sectors.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["loja", "base"]);
        assert_eq!(v.sectors[0].label, "A loja");
        assert_eq!(v.sectors[0].age, "há 2 h");
        assert_eq!(v.sectors[0].by, "loja-chefe");

        sheets.remove("base");
        let v = view(&company(), Some(&sheets), &[], None, 0);
        assert_eq!(v.sectors.len(), 1);
        assert_eq!(view(&company(), None, &[], None, 0), BoardView::default());
    }

    #[test]
    fn the_view_joins_each_named_session_as_it_is_now() {
        let mut f = full();
        f["sessoes"] = json!(["loja-codigo", "fechada", "sumiu"]);
        let mut sheets = BTreeMap::new();
        sheets.insert("loja".to_string(), sheet(json!([f]), 0));
        let l = line("andando", 1000);
        let rows = [
            Live {
                name: "loja-codigo",
                open: true,
                line: Some(&l),
            },
            Live {
                name: "fechada",
                open: false,
                line: None,
            },
        ];
        let v = view(&company(), Some(&sheets), &rows, None, 1600);
        let s = &v.sectors[0].fronts[0].sessions;
        assert_eq!(s[0].place, "open");
        let lv = s[0].line.as_ref().unwrap();
        assert_eq!(
            (lv.word.as_str(), lv.age.as_str()),
            ("andando", "há 10 min")
        );
        assert_eq!(lv.next.as_deref(), Some("ler o teste"));
        assert_eq!((s[1].place.as_str(), s[1].line.is_none()), ("closed", true));
        assert_eq!((s[2].place.as_str(), s[2].line.is_none()), ("gone", true));
    }

    #[test]
    fn a_request_is_open_gone_or_unknown() {
        let mut sheets = BTreeMap::new();
        sheets.insert("loja".to_string(), sheet(json!([full()]), 0));
        let open: Vec<String> = vec!["abcdef1234567890".into()];
        let v = view(&company(), Some(&sheets), &[], Some(&open), 0);
        let his = &v.sectors[0].fronts[0].his;
        assert_eq!(his[0].open, Some(true), "matched by its start");
        assert_eq!(his[1].open, None, "no id: nothing to say");

        let v = view(&company(), Some(&sheets), &[], Some(&[]), 0);
        assert_eq!(v.sectors[0].fronts[0].his[0].open, Some(false));

        let v = view(&company(), Some(&sheets), &[], None, 0);
        assert_eq!(
            v.sectors[0].fronts[0].his[0].open, None,
            "no read: nothing is gone"
        );
    }

    #[test]
    fn fronts_with_something_of_his_come_first_in_the_chiefs_order() {
        let quiet = |id: &str| json!({"id": id, "titulo": id, "onde": "Y"});
        let gone = json!({"id": "gone", "titulo": "G", "onde": "Y", "dele": [{"texto": "x", "id": "00000000"}]});
        let mut sheets = BTreeMap::new();
        sheets.insert(
            "loja".to_string(),
            sheet(json!([quiet("a"), full(), gone, quiet("b")]), 0),
        );
        let open: Vec<String> = vec!["abcdef12".into()];
        let v = view(&company(), Some(&sheets), &[], Some(&open), 0);
        let ids: Vec<&str> = v.sectors[0].fronts.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, ["vitrine", "a", "gone", "b"]);
    }
}

/// The edges of every limit and rule, one at a time: each N passes and each N+1 is refused, and
/// each field keeps its own rule (the mutant pass of the review of #230).
#[cfg(test)]
mod edges {
    use super::*;
    use serde_json::json;

    fn base() -> Value {
        json!({"id": "f", "titulo": "T", "onde": "O."})
    }

    fn one(set: impl FnOnce(&mut Value)) -> Result<Vec<Front>, String> {
        let mut f = base();
        set(&mut f);
        parse(&json!([f]))
    }

    fn number(over: Value) -> Value {
        let mut n = json!({"valor": "1", "rotulo": "r", "fonte": "f", "lido": "29/11 13:21"});
        for (k, v) in over.as_object().unwrap() {
            n[k] = v.clone();
        }
        n
    }

    fn texts(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("item {i}")).collect()
    }

    #[test]
    fn each_count_passes_at_its_max_and_is_refused_one_past_it() {
        let fronts = |n: usize| -> Value {
            Value::Array(
                (0..n)
                    .map(|i| json!({"id": format!("f{i}"), "titulo": "T", "onde": "O."}))
                    .collect(),
            )
        };
        assert!(parse(&fronts(FRONTS_MAX)).is_ok());
        assert!(parse(&fronts(FRONTS_MAX + 1)).is_err());

        assert!(one(|f| f["andou"] = json!(texts(MOVED_MAX))).is_ok());
        assert_eq!(
            one(|f| f["andou"] = json!(texts(MOVED_MAX + 1))),
            Err("O campo andou da frente f leva até 3 itens.".into())
        );
        let his = |n: usize| -> Value {
            Value::Array((0..n).map(|i| json!({"texto": format!("h{i}")})).collect())
        };
        assert!(one(|f| f["dele"] = his(HIS_MAX)).is_ok());
        assert_eq!(
            one(|f| f["dele"] = his(HIS_MAX + 1)),
            Err("O campo dele da frente f leva até 8 itens.".into())
        );
        let sessions =
            |n: usize| -> Value { Value::Array((0..n).map(|i| json!(format!("s{i}"))).collect()) };
        assert!(one(|f| f["sessoes"] = sessions(SESSIONS_MAX)).is_ok());
        assert_eq!(
            one(|f| f["sessoes"] = sessions(SESSIONS_MAX + 1)),
            Err("O campo sessoes da frente f leva até 6 sessões.".into())
        );
        let numbers =
            |n: usize| -> Value { Value::Array((0..n).map(|_| number(json!({}))).collect()) };
        assert!(one(|f| f["numeros"] = numbers(NUMBERS_MAX)).is_ok());
        assert_eq!(
            one(|f| f["numeros"] = numbers(NUMBERS_MAX + 1)),
            Err("O campo numeros da frente f leva até 8 números.".into())
        );
    }

    /// Each text field: its max passes, one past it is refused by its name, a line break is refused,
    /// and the empty one is refused (`proximo`, which may be empty, aside).
    #[test]
    fn each_text_field_keeps_its_own_rule() {
        type Set = fn(&mut Value, Value);
        let fields: [(&str, usize, Set); 8] = [
            ("titulo", TITLE_MAX, |f, v| f["titulo"] = v),
            ("onde", SENTENCE_MAX, |f, v| f["onde"] = v),
            ("andou", SENTENCE_MAX, |f, v| f["andou"] = json!([v])),
            ("proximo", SENTENCE_MAX, |f, v| f["proximo"] = v),
            ("dele", SENTENCE_MAX, |f, v| {
                f["dele"] = json!([{"texto": v}])
            }),
            ("valor", VALUE_MAX, |f, v| {
                f["numeros"] = json!([number(json!({"valor": v}))])
            }),
            ("rotulo", LABEL_MAX, |f, v| {
                f["numeros"] = json!([number(json!({"rotulo": v}))])
            }),
            ("fonte", SOURCE_MAX, |f, v| {
                f["numeros"] = json!([number(json!({"fonte": v}))])
            }),
        ];
        for (field, max, set) in fields {
            assert!(
                one(|f| set(f, json!("a".repeat(max)))).is_ok(),
                "{field} at {max}"
            );
            assert_eq!(
                one(|f| set(f, json!("a".repeat(max + 1)))),
                Err(format!(
                    "O campo {field} da frente f passa de {max} caracteres."
                )),
                "{field} one past"
            );
            assert_eq!(
                one(|f| set(f, json!("uma\nduas"))),
                Err(format!(
                    "O campo {field} da frente f tem uma quebra de linha ou um caractere de controle."
                )),
                "{field} break"
            );
            assert!(one(|f| set(f, json!("tab\there"))).is_err(), "{field} tab");
            if field == "proximo" {
                assert!(one(|f| set(f, json!(""))).is_ok());
                assert!(one(|f| set(f, json!("   "))).is_ok());
            } else {
                assert_eq!(
                    one(|f| set(f, json!(""))),
                    Err(format!("O campo {field} da frente f está vazio.")),
                    "{field} empty"
                );
            }
        }
    }

    #[test]
    fn lengths_are_characters_not_bytes() {
        assert!(one(|f| f["titulo"] = json!("é".repeat(TITLE_MAX))).is_ok());
        assert!(one(|f| f["titulo"] = json!("é".repeat(TITLE_MAX + 1))).is_err());
        assert!(one(|f| f["onde"] = json!("ç".repeat(SENTENCE_MAX))).is_ok());
    }

    #[test]
    fn the_read_time_is_exactly_dd_mm_hh_mm() {
        let read = |lido: &str| one(|f| f["numeros"] = json!([number(json!({"lido": lido}))]));
        assert!(read("29/11 13:21").is_ok());
        assert!(read("01/01 00:00").is_ok());
        for bad in [
            "29-11 13:21",
            "29/11-13:21",
            "29/11 13.21",
            "29/11 13:2x",
            "x9/11 13:21",
            "2x/11 13:21",
            "29/x1 13:21",
            "29/1x 13:21",
            "29/11 x3:21",
            "29/11 1x:21",
            "29/11 13:x1",
            "29/11 13:211",
            "2/11 13:21",
            "",
            "29/11 13:21 ",
        ] {
            assert!(read(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_request_id_is_8_to_16_lowercase_hexadecimals() {
        let id = |rid: &str| one(|f| f["dele"] = json!([{"texto": "x", "id": rid}]));
        assert!(id("abcdef12").is_ok());
        assert!(id("0123456789abcdef").is_ok());
        for bad in [
            "abcdef1",
            "0123456789abcdef0",
            "abcdefg1",
            "ABCDEF12",
            "abcdef1 ",
            "abc-ef12",
        ] {
            assert!(id(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_front_id_and_a_session_name_follow_the_names_rule() {
        let front = |id: &str| parse(&json!([{"id": id, "titulo": "T", "onde": "O."}]));
        let session = |name: &str| one(|f| f["sessoes"] = json!([name]));
        assert!(front(&"a".repeat(40)).is_ok());
        assert!(front("a-1").is_ok());
        assert!(session(&"a".repeat(40)).is_ok());
        for bad in [
            String::new(),
            "a".repeat(41),
            "Abc".into(),
            "a b".into(),
            "a_b".into(),
            "á".into(),
        ] {
            assert!(front(&bad).is_err(), "front {bad:?}");
            assert!(session(&bad).is_err(), "session {bad:?}");
        }
    }

    #[test]
    fn unknown_fields_are_refused_in_an_item_of_his_and_in_a_stored_sheet() {
        let r = one(|f| f["dele"] = json!([{"texto": "x", "extra": 1}]));
        assert!(r.unwrap_err().starts_with("A frente f não lê:"));
        let sheet =
            r#"{"profiles": {"p": {"loja": {"at": 1, "by": "x", "fronts": [], "extra": 1}}}}"#;
        assert!(Board::from_json(sheet).is_err());
        let ok = r#"{"profiles": {"p": {"loja": {"at": 1, "by": "x", "fronts": []}}}}"#;
        assert!(Board::from_json(ok).is_ok());
    }

    #[test]
    fn an_item_that_is_no_object_is_refused_by_its_place() {
        assert_eq!(
            parse(&json!([base(), "texto"])),
            Err("A frente 2 não é um objeto.".into())
        );
        assert_eq!(
            parse(&json!([{"titulo": "T", "onde": "O.", "x": 1}])),
            Err("A frente 1 tem um campo que o quadro não conhece: x.".into())
        );
    }

    #[test]
    fn set_replaces_the_sector_and_keeps_the_others() {
        let sheet = |at: i64| Sheet {
            at,
            by: "x".into(),
            fronts: vec![],
            moved_at: BTreeMap::new(),
        };
        let mut b = Board::default();
        b.set("p", "loja", sheet(1));
        b.set("p", "base", sheet(2));
        b.set("p", "loja", sheet(3));
        b.set("q", "loja", sheet(4));
        assert_eq!(b.profiles["p"]["loja"].at, 3);
        assert_eq!(b.profiles["p"]["base"].at, 2);
        assert_eq!(b.profiles["q"]["loja"].at, 4);
        assert_eq!(b.profiles["p"].len(), 2);
    }

    const THREE: &str = r#"{"p": {"setores": [
        {"id": "loja", "rotulo": "A loja", "pastas": ["/r/a"], "postos": [{"nome": "loja-chefe", "cargo": "chefe"}]},
        {"id": "base", "rotulo": "A base", "pastas": ["/r/b"], "postos": [{"nome": "base-chefe", "cargo": "chefe"}]},
        {"id": "casa", "rotulo": "A casa", "pastas": ["/r/c"], "postos": [{"nome": "casa-chefe", "cargo": "chefe"}]}
    ]}}"#;

    fn sheet_of(fronts: Value, at: i64) -> Sheet {
        Sheet {
            at,
            by: "loja-chefe".into(),
            fronts: parse(&fronts).unwrap(),
            moved_at: BTreeMap::new(),
        }
    }

    #[test]
    fn the_view_follows_the_company_order_whatever_the_sheets_order() {
        let c = company::from_json(THREE, "p").unwrap().unwrap();
        let mut sheets = BTreeMap::new();
        for id in ["casa", "base", "loja"] {
            sheets.insert(id.to_string(), sheet_of(json!([]), 0));
        }
        let v = view(&c, Some(&sheets), &[], None, 0);
        let ids: Vec<&str> = v.sectors.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["loja", "base", "casa"]);
    }

    #[test]
    fn the_view_carries_every_field_and_the_boards_own_age() {
        let c = company::from_json(THREE, "p").unwrap().unwrap();
        let front = json!({
            "id": "f", "titulo": "T", "onde": "O.", "andou": ["A."], "proximo": "P.",
            "dele": [{"texto": "D.", "id": "abcdef12"}], "sessoes": ["s1"],
            "numeros": [{"valor": "1", "rotulo": "r", "fonte": "o painel", "lido": "29/11 13:21"}]
        });
        let mut sheets = BTreeMap::new();
        sheets.insert("loja".to_string(), sheet_of(json!([front]), 10_000));
        let line = Line {
            word: "esperando".into(),
            front: Some("a frente".into()),
            next: Some("o passo".into()),
            wait: Some("ele".into()),
            at: 10_000,
            conversation: None,
            ..Line::default()
        };
        let rows = [Live {
            name: "s1",
            open: true,
            line: Some(&line),
        }];
        let v = view(&c, Some(&sheets), &rows, None, 10_000 + 2 * 3600 + 59);
        let s = &v.sectors[0];
        assert_eq!(
            (s.label.as_str(), s.by.as_str(), s.age.as_str()),
            ("A loja", "loja-chefe", "há 2 h")
        );
        let f = &s.fronts[0];
        assert_eq!(
            (
                f.id.as_str(),
                f.title.as_str(),
                f.at.as_str(),
                f.next.as_str()
            ),
            ("f", "T", "O.", "P.")
        );
        assert_eq!(f.moved, ["A."]);
        assert_eq!(
            f.his,
            [HisView {
                text: "D.".into(),
                id: Some("abcdef12".into()),
                open: None
            }]
        );
        assert_eq!(f.numbers[0].source, "o painel");
        let l = f.sessions[0].line.as_ref().unwrap();
        assert_eq!(
            (
                l.word.as_str(),
                l.front.as_deref(),
                l.next.as_deref(),
                l.wait.as_deref(),
                l.age.as_str()
            ),
            (
                "esperando",
                Some("a frente"),
                Some("o passo"),
                Some("ele"),
                "há 2 h"
            )
        );
    }

    #[test]
    fn an_open_id_must_start_with_the_items_id_not_the_other_way() {
        let c = company::from_json(THREE, "p").unwrap().unwrap();
        let mut sheets = BTreeMap::new();
        sheets.insert(
            "loja".to_string(),
            sheet_of(json!([{"id": "f", "titulo": "T", "onde": "O.", "dele": [{"texto": "x", "id": "abcdef1234"}]}]), 0),
        );
        let open: Vec<String> = vec!["abcdef12".into()];
        let v = view(&c, Some(&sheets), &[], Some(&open), 0);
        assert_eq!(v.sectors[0].fronts[0].his[0].open, Some(false));
    }

    #[test]
    fn the_sort_puts_quiet_fronts_last_and_keeps_the_chiefs_order_in_each_group() {
        let c = company::from_json(THREE, "p").unwrap().unwrap();
        let quiet = |id: &str| json!({"id": id, "titulo": id, "onde": "O."});
        let his =
            |id: &str| json!({"id": id, "titulo": id, "onde": "O.", "dele": [{"texto": "x"}]});
        let mut sheets = BTreeMap::new();
        sheets.insert(
            "loja".to_string(),
            sheet_of(
                json!([quiet("q1"), his("h1"), quiet("q2"), his("h2"), quiet("q3")]),
                0,
            ),
        );
        let v = view(&c, Some(&sheets), &[], None, 0);
        let ids: Vec<&str> = v.sectors[0].fronts.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, ["h1", "h2", "q1", "q2", "q3"]);
        // with no his item at all, the chief's order stays as written
        sheets.insert(
            "loja".to_string(),
            sheet_of(json!([quiet("z"), quiet("a"), quiet("m")]), 0),
        );
        let v = view(&c, Some(&sheets), &[], None, 0);
        let ids: Vec<&str> = v.sectors[0].fronts.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, ["z", "a", "m"]);
    }
}

/// What goes on the wire to the window, pinned to the very file the window's tests and the
/// compare scene read (`tests/harness/board-message.json`), so the two sides cannot drift: the
/// view speaks English, whatever words the chief wrote the board in (review of #231).
#[cfg(test)]
mod wire {
    use super::*;
    use crate::company::Line;
    use crate::proto::{self, Message};
    use serde_json::{Value, json};

    const FILE: &str = include_str!("../../tests/harness/board-message.json");

    #[test]
    fn the_board_message_on_the_wire_is_the_file_the_window_reads() {
        let company = crate::company::from_json(
            r#"{"perfil-teste": {"setores": [
              {"id": "loja", "rotulo": "A loja", "pastas": ["/r/loja"], "postos": [{"nome": "loja-chefe", "cargo": "chefe"}]},
              {"id": "horta", "rotulo": "A horta", "pastas": ["/r/horta"], "postos": [{"nome": "horta-chefe", "cargo": "chefe"}]}
            ]}}"#,
            "perfil-teste",
        )
        .unwrap()
        .unwrap();
        let now = 1_000_000;
        let loja = parse(&json!([
            {"id": "vitrine", "titulo": "A vitrine nova",
             "onde": "A vitrine está pronta e espera o ok para entrar no ar.",
             "andou": ["A revisão do vitrine #21 passou às 10:00.", "As fotos novas subiram às 11:30."],
             "proximo": "Juntar o #21 e conferir a página no ar.",
             "dele": [{"texto": "Juntar o vitrine #21.", "id": "a1b2c3d4"},
                      {"texto": "Escolher a cor do botão.", "id": "a9b8c7d6"}],
             "sessoes": ["site-novo"],
             "numeros": [
                {"valor": "R$ 12,50", "rotulo": "gasto hoje", "fonte": "o painel inventado", "lido": "29/11 13:21"},
                {"valor": "3 contas", "rotulo": "do anúncio hoje", "fonte": "o painel inventado", "lido": "29/11 13:21"}]},
            {"id": "app-store", "titulo": "A loja na App Store",
             "onde": "O envio espera a revisão da Apple, sem sessão aberta.",
             "proximo": "Ler a resposta da revisão amanhã às 09:00."}
        ]))
        .unwrap();
        let horta = parse(&json!([
            {"id": "chaves", "titulo": "As chaves da horta",
             "onde": "A troca das chaves anda sozinha e acaba hoje.",
             "andou": ["Duas das três chaves foram trocadas."],
             "proximo": "Trocar a terceira chave às 18:00.",
             "sessoes": ["jardim"]}
        ]))
        .unwrap();
        let mut board = Board::default();
        board.set(
            "perfil-teste",
            "loja",
            Sheet {
                at: now - 7200,
                by: "loja-chefe".into(),
                fronts: loja,
                moved_at: BTreeMap::new(),
            },
        );
        board.set(
            "perfil-teste",
            "horta",
            Sheet {
                at: now - 1200,
                by: "central".into(),
                fronts: horta,
                moved_at: BTreeMap::new(),
            },
        );
        let line = |word: &str, wait: Option<&str>, ago: i64| Line {
            word: word.into(),
            front: None,
            next: None,
            wait: wait.map(str::to_string),
            at: now - ago,
            conversation: None,
            ..Line::default()
        };
        let (waits, going) = (
            line("esperando", Some("ele"), 7200),
            line("andando", None, 300),
        );
        let rows = [
            Live {
                name: "site-novo",
                open: true,
                line: Some(&waits),
            },
            Live {
                name: "jardim",
                open: true,
                line: Some(&going),
            },
        ];
        let open = vec!["a1b2c3d4e5f60718".to_string()];
        let board = view(
            &company,
            board.profiles.get("perfil-teste"),
            &rows,
            Some(&open),
            now,
        );
        let sent = proto::encode(&Message::Board {
            profile: "perfil-teste".into(),
            board,
        });
        let sent: Value = serde_json::from_str(&sent).unwrap();
        let file: Value = serde_json::from_str(FILE).unwrap();
        assert_eq!(
            sent,
            file,
            "the wire:\n{}",
            serde_json::to_string_pretty(&sent).unwrap()
        );
    }

    #[test]
    fn a_rewrite_keeps_the_time_of_each_andou_that_did_not_change() {
        let f = |id: &str, moved: &[&str]| json!({"id": id, "titulo": id, "onde": "andando", "andou": moved});
        let before = Sheet {
            at: 100,
            by: "loja-chefe".into(),
            fronts: parse(&json!([f("a", &["um."]), f("b", &["dois."]), f("c", &[])])).unwrap(),
            moved_at: BTreeMap::from([("a".to_string(), 60), ("b".to_string(), 90)]),
        };
        // "a" keeps its last andou (one more before it), "b" has a new one, "c" has none, "d" is new.
        let fronts = parse(&json!([
            f("a", &["zero.", "um."]),
            f("b", &["três."]),
            f("c", &[]),
            f("d", &["quatro."])
        ]))
        .unwrap();
        let want = |a: i64| {
            BTreeMap::from([
                ("a".to_string(), a),
                ("b".to_string(), 300),
                ("d".to_string(), 300),
            ])
        };
        assert_eq!(moved_at(Some(&before), &fronts, 300), want(60));
        // A sheet written before the stamp: what did not change keeps that sheet's own time.
        let bare = Sheet {
            moved_at: BTreeMap::new(),
            ..before.clone()
        };
        assert_eq!(moved_at(Some(&bare), &fronts, 300), want(100));
        assert_eq!(moved_at(None, &fronts, 300), want(300));
    }
}
