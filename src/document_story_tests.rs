use super::*;

fn mapping(image: &[u8], parent: &fat12::FileRecord, name: &str) -> SparseStream {
    let bytes = fat12::file_bytes(image, parent);
    let sources = parent
        .data_lbas
        .iter()
        .flat_map(|l| (*l as usize * 512..(*l as usize + 1) * 512).map(Some))
        .take(bytes.len())
        .collect::<Vec<_>>();
    let trace = Arc::new(Mutex::new(Trace {
        allow_holes: false,
        reads: vec![],
        work: 0,
    }));
    let reader = Reader {
        bytes: bytes.clone(),
        sources: sources.clone(),
        position: 0,
        trace: trace.clone(),
    };
    let mut compound = cfb::OpenOptions::new().strict().open_with(reader).unwrap();
    trace.lock().unwrap().allow_holes = true;
    stream(&mut compound, name, &trace, &bytes, &sources).unwrap()
}
fn put(image: &mut [u8], map: &SparseStream, at: usize, data: &[u8]) {
    for (i, b) in data.iter().enumerate() {
        image[map.sources[at + i].unwrap()] = *b;
    }
}
pub(super) fn fixture_stories(compressed: bool) -> (Vec<u8>, fat12::FileRecord) {
    let (mut image, parent, _) = fixture(compressed, true);
    let word = mapping(&image, &parent, "/WordDocument");
    let table = mapping(&image, &parent, "/1Table");
    for at in [80, 84, 92, 96, 100, 104] {
        put(&mut image, &word, at, &4u32.to_le_bytes());
    }
    put(&mut image, &table, 9, &925u32.to_le_bytes()); // 900 body + six parts + final guard
    for (i, text) in ["Ftn\r", "Hdr\r", "Cmt\r", "End\r", "Box\r", "Hbx\r"]
        .iter()
        .enumerate()
    {
        let at = 1024 + (900 + i * 4) * if compressed { 1 } else { 2 };
        let bytes = if compressed {
            text.as_bytes().to_vec()
        } else {
            text.encode_utf16().flat_map(u16::to_le_bytes).collect()
        };
        put(&mut image, &word, at, &bytes);
    }
    (image, parent)
}
#[test]
fn all_six_document_parts_keep_local_and_global_cp_separate_with_exact_sources() {
    for compressed in [false, true] {
        let (image, parent) = fixture_stories(compressed);
        let before = hash(&image);
        let main = extract(&image, &parent, &BTreeSet::new()).unwrap();
        assert_eq!(main.main_characters, Some(900));
        assert!(main.subdocument.is_none());
        let docs = stories::recover(&image, &parent, &BTreeSet::new());
        assert_eq!(docs.len(), 6);
        for (i, (doc, expected)) in docs
            .iter()
            .zip(["Ftn\r", "Hdr\r", "Cmt\r", "End\r", "Box\r", "Hbx\r"])
            .enumerate()
        {
            let scope = doc.subdocument.as_ref().unwrap();
            assert_eq!(scope.global_cp_start, 900 + i * 4);
            assert_eq!(doc.main_characters, Some(4));
            assert_eq!(doc.parent.path, parent.path);
            assert_eq!(doc.segments[0].cp_start, 0);
            assert_eq!(doc.segments[0].text, expected);
            assert!(doc.segments[0].path.contains(&scope.kind));
            let encoded = doc.segments[0]
                .source_extents
                .iter()
                .flat_map(|e| {
                    image[e.source_byte_offset..e.source_byte_offset + e.bytes]
                        .iter()
                        .copied()
                })
                .collect::<Vec<_>>();
            assert_eq!(encoded.len(), 4 * if compressed { 1 } else { 2 });
            assert!(!doc.repaired_original && !doc.customer_delivery_certified);
        }
        assert_eq!(hash(&image), before);
    }
}
#[test]
fn subdocument_piece_total_and_scope_tampering_are_refused_not_guessed() {
    let (mut image, parent) = fixture_stories(false);
    let table = mapping(&image, &parent, "/1Table");
    put(&mut image, &table, 9, &924u32.to_le_bytes()); // Missing required final guard CP.
    let docs = stories::recover(&image, &parent, &BTreeSet::new());
    assert_eq!(docs.len(), 6);
    assert!(
        docs.iter()
            .all(|d| d.refusal.is_some() && d.segments.is_empty())
    );
    // A rejected extension does not discard independently valid main text.
    assert_eq!(
        extract(&image, &parent, &BTreeSet::new())
            .unwrap()
            .main_characters,
        Some(900)
    );
    let mut fib = vec![0; 426];
    fib[76..80].copy_from_slice(&10u32.to_le_bytes());
    fib[84..88].copy_from_slice(&4u32.to_le_bytes());
    let mut scope = stories::Evidence {
        kind: "headers_footers".into(),
        global_cp_start: 10,
        declared_positions: 4,
        fib_count_offset: 84,
    };
    stories::validate_scope(&fib, 15, &scope).unwrap();
    scope.global_cp_start = 11;
    assert!(stories::validate_scope(&fib, 15, &scope).is_err());
    scope.global_cp_start = 10;
    scope.kind = "footnotes".into();
    assert!(stories::validate_scope(&fib, 15, &scope).is_err());
    fib[84..88].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(stories::validate_scope(&fib, 15, &scope).is_err());
}
#[test]
fn missing_disputed_metadata_and_payload_are_never_document_part_text() {
    let (image, parent) = fixture_stories(false);
    let word = mapping(&image, &parent, "/WordDocument");
    let missing = (word.sources[1024 + 900 * 2].unwrap() / 512) as u64;
    let docs = stories::recover(&image, &parent, &BTreeSet::from([missing]));
    assert_eq!(docs.len(), 6);
    for doc in docs {
        assert!(doc.segments.is_empty());
        assert_eq!(
            doc.missing_text.iter().map(|g| g.cp_count).sum::<usize>(),
            4
        );
    }
    assert!(stories::recover(&image, &parent, &BTreeSet::from([0])).is_empty());
    let header = (word.sources[84].unwrap() / 512) as u64;
    assert!(stories::recover(&image, &parent, &BTreeSet::from([header])).is_empty());
}
#[test]
fn document_part_html_is_localized_escaped_and_separate_from_body() {
    let (image, parent) = fixture_stories(false);
    let doc = stories::recover(&image, &parent, &BTreeSet::new()).remove(1);
    let hu = readable_html::render_in_language(
        &doc,
        "source.img",
        &hash(&image),
        crate::final_report::Language::Hungarian,
    )
    .unwrap();
    let en = readable_html::render_in_language(
        &doc,
        "source.img",
        &hash(&image),
        crate::final_report::Language::English,
    )
    .unwrap();
    assert!(hu.contains("Élőfejek és élőlábak") && hu.contains("nincs a főszövegbe beillesztve"));
    assert!(en.contains("Headers and footers") && en.contains("not inserted into the main body"));
    assert!(hu.contains("Hdr") && en.contains("Hdr"));
    assert_ne!(hu, en);
}
