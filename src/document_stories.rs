//! MS-DOC 2.3 / FibRgLw97: disjoint subdocument CP ranges, not inferred text.
//! https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/37713d3c-a0c8-40f5-821f-bc9622c7de48
//! https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/1caae71f-35c4-49d7-adf0-af5fc766331c
use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub kind: String,
    pub global_cp_start: usize,
    pub declared_positions: usize,
    pub fib_count_offset: usize,
}
const FIELDS: [(&str, usize); 6] = [
    ("footnotes", 80),
    ("headers_footers", 84),
    ("comments", 92),
    ("endnotes", 96),
    ("textboxes", 100),
    ("header_textboxes", 104),
];
pub(crate) fn label(kind: &str, language: crate::final_report::Language) -> &str {
    use crate::final_report::Language::Hungarian;
    match (kind, language == Hungarian) {
        ("footnotes", true) => "Lábjegyzetek",
        ("footnotes", false) => "Footnotes",
        ("headers_footers", true) => "Élőfejek és élőlábak",
        ("headers_footers", false) => "Headers and footers",
        ("comments", true) => "Megjegyzések",
        ("comments", false) => "Comments",
        ("endnotes", true) => "Végjegyzetek",
        ("endnotes", false) => "Endnotes",
        ("textboxes", true) => "Szövegdobozok",
        ("textboxes", false) => "Textboxes",
        ("header_textboxes", true) => "Élőfej-szövegdobozok",
        ("header_textboxes", false) => "Header textboxes",
        _ => kind,
    }
}
fn scopes(fib: &[u8]) -> Result<Vec<Evidence>, String> {
    let mut start = u32at(fib, 76);
    let mut result = vec![];
    for (kind, at) in FIELDS {
        let count = u32at(fib, at);
        let end = start
            .checked_add(count)
            .filter(|end| *end <= MAX_CHARACTERS * 4)
            .ok_or("Word subdocument count/combined CP ceiling")?;
        if count > MAX_CHARACTERS {
            return Err("Word subdocument character ceiling".into());
        }
        if count > 0 {
            result.push(Evidence {
                kind: kind.into(),
                global_cp_start: start,
                declared_positions: count,
                fib_count_offset: at,
            });
        }
        start = end;
    }
    Ok(result)
}
pub(super) fn validate_scope(fib: &[u8], last_cp: usize, scope: &Evidence) -> Result<(), String> {
    let declared = scopes(fib)?;
    let end = declared
        .last()
        .map_or(u32at(fib, 76), |s| s.global_cp_start + s.declared_positions);
    if !declared.contains(scope) || end.checked_add(1) != Some(last_cp) {
        return Err("Word subdocument/FIB/piece-table scope disagrees; no interpretation".into());
    }
    Ok(())
}
fn streams(
    mapping: &SparseStream,
    parent: &fat12::FileRecord,
) -> Result<(SparseStream, SparseStream, BTreeSet<u64>), String> {
    let trace = Arc::new(Mutex::new(Trace {
        allow_holes: false,
        reads: vec![],
        work: 0,
    }));
    let reader = Reader {
        bytes: mapping.bytes.clone(),
        sources: mapping.sources.clone(),
        position: 0,
        trace: trace.clone(),
    };
    let mut compound = cfb::OpenOptions::new()
        .strict()
        .max_buffer_size(8192)
        .open_with(reader)
        .map_err(|e| e.to_string())?;
    let mut metadata = parent
        .metadata_lbas
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    for &(at, n) in &trace.lock().unwrap().reads {
        metadata.extend(
            mapping.sources[at..at + n]
                .iter()
                .flatten()
                .map(|b| (*b / 512) as u64),
        );
    }
    trace.lock().unwrap().allow_holes = true;
    let word = stream(
        &mut compound,
        "/WordDocument",
        &trace,
        &mapping.bytes,
        &mapping.sources,
    )?;
    let fib = known(&word, 0, 426)?;
    if u16at(fib, 0) != 0xa5ec {
        return Err("Subdocument decoder requires supported Word97+ FIB".into());
    }
    let name = if u16at(fib, 10) & 0x200 != 0 {
        "/1Table"
    } else {
        "/0Table"
    };
    let table = stream(
        &mut compound,
        name,
        &trace,
        &mapping.bytes,
        &mapping.sources,
    )?;
    Ok((word, table, metadata))
}
pub(super) fn recover(
    image: &[u8],
    parent: &fat12::FileRecord,
    bad: &BTreeSet<u64>,
) -> Vec<Document> {
    if parent.metadata_lbas.iter().any(|l| bad.contains(l)) {
        return vec![];
    }
    let Ok(mapping) = parent_mapping(image, parent, bad) else {
        return vec![];
    };
    let Ok((word, table, metadata)) = streams(&mapping, parent) else {
        return vec![];
    };
    let Ok(fib) = known(&word, 0, 426) else {
        return vec![];
    };
    let Ok(scopes) = scopes(fib) else {
        return vec![];
    };
    scopes
        .into_iter()
        .map(|scope| {
            decode_streams_view(parent, &word, &table, metadata.clone(), Some(scope.clone()))
                .unwrap_or_else(|error| Document {
                    parent: parent.clone(),
                    status: "refused_subdocument_preserved_as_raw_fragments".into(),
                    refusal: Some(error),
                    main_characters: Some(scope.declared_positions),
                    table_stream: None,
                    metadata_lbas: metadata.iter().copied().collect(),
                    segments: vec![],
                    missing_text: vec![],
                    repaired_original: false,
                    customer_delivery_certified: false,
                    cfb_recovery: None,
                    strict_parser_refusal: None,
                    readable_edition: None,
                    edition_refusal: None,
                    incomplete_fib: None,
                    content_detection: None,
                    legacy_text: None,
                    subdocument: Some(scope),
                })
        })
        .collect()
}
