//! Offline readable editions: generated presentation, never a repaired original.
use super::Document;
use std::fmt::Write;

fn escaped(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\r' | '\n' | '\t' => out.push(c),
            c if c.is_control() => {
                write!(out, "\\u{{{:04X}}}", c as u32).unwrap();
            }
            _ => out.push(c),
        }
    }
    out
}
pub(super) fn render(doc: &Document, source: &str, sha: &str) -> Result<String, String> {
    if doc.segments.is_empty() {
        return Err("No readable text for edition".into());
    }
    let mut html = String::from(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"><title>FluxVault — recovered text edition</title><style>
:root{color-scheme:light}*{box-sizing:border-box}body{margin:0;background:#f1f4f8;color:#203047;font:16px/1.65 system-ui,Segoe UI,sans-serif}main{max-width:940px;margin:36px auto;padding:0 24px 48px}header,.segment,aside{background:#fff;border:1px solid #d6dfeb;border-radius:12px;padding:24px;margin-bottom:18px}.eyebrow{font-size:12px;font-weight:700;letter-spacing:.12em;color:#426391}h1{font-size:27px;line-height:1.2;overflow-wrap:anywhere}h2{font-size:16px;margin:0 0 12px}.warning,.gap{border-left:5px solid #b23336;background:#fff4f3}.gap{padding:16px 20px;margin:16px 0;border-radius:6px;color:#792627}.meta{font-size:13px;color:#556880;overflow-wrap:anywhere}.segment pre{font:16px/1.7 system-ui,Segoe UI,sans-serif;white-space:pre-wrap;overflow-wrap:anywhere;margin:0}.range{font-size:12px;letter-spacing:.04em;color:#426391}code{font-size:12px}footer{font-size:12px;color:#556880}@media(max-width:600px){main{margin:18px auto;padding:0 12px 28px}header,.segment,aside{padding:18px}}@media print{body{background:white}main{margin:0;max-width:none;padding:0}header,.segment,aside{border-radius:0}h2,.range{break-after:avoid}.gap{break-inside:avoid}}
</style></head><body><main><header><div class="eyebrow">FLUXVAULT / FORENSIC RECOVERY EDITION</div>"#,
    );
    let (description, count_label) = if doc.subdocument.is_some() {
        (
            "Readable separately mapped document-part text.",
            "Declared document-part positions:",
        )
    } else {
        (
            "Readable main-text segments from an incomplete Word document.",
            "Declared main-text positions:",
        )
    };
    write!(html,"<h1>{}</h1><p>{description}</p><div class=\"meta\">Source image: {}<br>SHA-256: <code>{}</code><br>{count_label} {} · Readable: {} · Missing/invalid: {}</div></header>",escaped(&doc.parent.path),escaped(source),escaped(sha),doc.main_characters.unwrap_or(0),doc.segments.iter().map(|s|s.cp_count).sum::<usize>(),doc.missing_text.iter().map(|g|g.cp_count).sum::<usize>()).unwrap();
    if let Some(scope) = &doc.subdocument {
        write!(html,"<aside class=\"warning\"><h2>Recovered document part</h2><p>{}</p><p>Local CP ranges belong only to this part. Original global CP start: {}. This text is not inserted into the main body; page placement, note numbering and anchor associations remain unverified.</p></aside>",escaped(super::story_label(&scope.kind,crate::final_report::Language::English)),scope.global_cp_start).unwrap();
    }
    html.push_str("<aside class=\"warning\"><h2>Generated edition — not the original document</h2><p>Only source-mapped readable text is shown. Missing positions are marked, never guessed. Segment boundaries remain visible. Formatting, tables, pictures, fields, revisions and original meaning are not reconstructed or certified. This HTML is a new presentation of forensic text, not a repaired DOC.</p><p class=\"meta\">CP ranges are zero-based Word character positions (UTF-16 code units). Non-whitespace control characters are displayed as literal Unicode escape labels. Consult word-text.json and the separate text files for original decoded characters and exact source extents.</p></aside>");
    if let Some(detection) = &doc.content_detection {
        write!(
            html,
            "<aside class=\"warning\"><h2>Content-based format detection</h2><p>{}</p></aside>",
            escaped(detection)
        )
        .unwrap();
    }
    if let Some(evidence) = &doc.cfb_recovery {
        write!(html,"<aside class=\"warning\"><h2>Partial compound-file metadata</h2><p>{}</p><p class=\"meta\">{} unavailable directory entries; {} unrelated allocation exceptions. Entire original container remains unverified.</p></aside>",escaped(&evidence.warning),evidence.missing_directory_stream_ids.len(),evidence.allocation_issues.len()).unwrap();
        if !evidence.ignored_storage_fields.is_empty() {
            write!(html,"<aside class=\"warning\"><h2>Unused storage fields retained</h2><p>{} storage entries contain nonzero start/size fields. These fields do not describe streams for storage objects; their original bytes are recorded in word-text.json, not followed as allocation or rewritten. Required stream, root mini-stream and sibling-tree checks remain enforced.</p></aside>", evidence.ignored_storage_fields.len()).unwrap();
        }
    }
    if let Some(evidence) = &doc.incomplete_fib {
        write!(html,"<aside class=\"warning\"><h2>Incomplete Word header — text-only candidate</h2><p>{}</p><p class=\"meta\">Unavailable extension count at Word stream byte {}. Supported-header exclusion ends at byte {}; this is a conservative search bound, not a reconstructed header.</p></aside>",escaped(&evidence.warning),evidence.unavailable_extension_count_offset,evidence.supported_header_exclusion_end).unwrap();
    }
    if let Some(evidence) = &doc.legacy_text {
        write!(html,"<aside class=\"warning\"><h2>Legacy Word6 text interpretation</h2><p>{}</p><p class=\"meta\">FIB charset: {} / language: {} / Windows-{} / {}</p></aside>",escaped(&evidence.warning),evidence.fib_charset,evidence.fib_language,evidence.code_page,escaped(&evidence.encoding_basis)).unwrap();
    }
    let mut events = doc
        .segments
        .iter()
        .enumerate()
        .map(|(i, s)| (s.cp_start, true, i))
        .chain(
            doc.missing_text
                .iter()
                .enumerate()
                .map(|(i, g)| (g.cp_start, false, i)),
        )
        .collect::<Vec<_>>();
    events.sort_unstable();
    for (_, segment, index) in events {
        if segment {
            let s = &doc.segments[index];
            write!(html,"<section class=\"segment\"><div class=\"range\">READABLE SEGMENT {} / CP {}–{} (end exclusive)</div><h2>{} positions · {}</h2><pre>{}</pre></section>",index+1,s.cp_start,s.cp_start+s.cp_count,s.cp_count,escaped(&s.encoding),escaped(&s.text)).unwrap();
        } else {
            let g = &doc.missing_text[index];
            write!(html,"<section class=\"gap\"><strong>MISSING / INVALID TEXT: CP {}–{} ({} positions)</strong><br>{}<br>No replacement text has been invented.</section>",g.cp_start,g.cp_start+g.cp_count,g.cp_count,escaped(&g.reason)).unwrap();
        }
        if html.len() > crate::fat12::MAX_IMAGE_BYTES {
            return Err("Readable edition size ceiling; text segments remain available".into());
        }
    }
    html.push_str("<footer>Generated by FluxVault. No active scripts, macros, remote assets or original-document execution. Text fragments/editions do not count as recovered whole files or certified customer documents.</footer></main></body></html>");
    if html.len() > crate::fat12::MAX_IMAGE_BYTES {
        return Err("Readable edition size ceiling; text segments remain available".into());
    }
    Ok(html)
}

pub(super) fn render_in_language(
    doc: &Document,
    source: &str,
    sha: &str,
    language: crate::final_report::Language,
) -> Result<String, String> {
    if language == crate::final_report::Language::English {
        return render(doc, source, sha);
    }
    let mut slots = crate::edition_language::Slots::default();
    let mut masked = doc.clone();
    if let Some(scope) = &mut masked.subdocument {
        scope.kind = slots.protect(super::story_label(&scope.kind, language).to_owned());
    }
    masked.parent.path = slots.protect(escaped(&doc.parent.path));
    for (original, segment) in doc.segments.iter().zip(&mut masked.segments) {
        segment.text = slots.protect(escaped(&original.text));
        segment.encoding = slots.protect(escaped(&original.encoding));
    }
    for gap in &mut masked.missing_text {
        gap.reason=slots.protect("Ez a szövegtartomány az olvasható forrásbájtokból nem volt igazolható. A pontos műszaki okot és forrástérképet a word-text.json tartalmazza.".into());
    }
    if let Some(note) = &mut masked.content_detection {
        *note=slots.protect("A fájl tartalma Word-adatfolyamokat tartalmaz a megtévesztő kiterjesztés ellenére. Az eredeti név és bájtok változatlanok; a szükséges Word/táblázat/FIB/CLX leképezések ellenőrizve vannak, de a teljes eredeti dokumentum épsége nem igazolt.".into());
    }
    if let Some(evidence) = &mut masked.cfb_recovery {
        evidence.warning=slots.protect(if evidence.inferred_header.is_some() {
            "FEJLÉC NÉLKÜLI SZERKEZETI SZÖVEGJELÖLT. Az eredeti összetett tároló teljes fejléce olvashatatlan. Egyedi, olvasható FAT és gyökérkönyvtár támasztja alá a feltételezett 512 bájtos, egy-FAT-os elrendezést. Csak külön ellenőrzött Word- és tábla-kiosztás/FIB/CLX alapján ismert szöveg szerepel; a fejléc nem lett helyreállítva. A mini-FAT, teljes tárolóazonosság, formázás és eredeti jelentés nem igazolt. Ez nem javított eredeti DOC."
        } else {
            "A szöveg csak a külön ellenőrizhető, olvasható Word- és tábla-adatfolyamokból származik. Hiányzó, független metaadatok áthidalása nem igazolja a teljes összetett tároló épségét vagy minden történeti tulajdonviszonyt. Kötelező metaadat vagy kiosztási kapcsolat nem lett kitalálva."
        }.into());
    }
    if let Some(evidence) = &mut masked.incomplete_fib {
        evidence.warning=slots.protect("A Word-fejléc nem teljesen olvasható. Csak a külön igazolt közös fejlécmezők és CLX-leképezés alapján történt főszövegkimentés. A hiányzó bővítményszám, tényleges verzió és teljes fejlécérvényesség ismeretlen marad; nem kerültek kitalálásra.".into());
    }
    if let Some(evidence) = &mut masked.legacy_text {
        evidence.warning=slots.protect("Régi Windows Word6 dokumentum külön szöveges értelmezése. A kódlap a támogatott FIB-karakterkészletből vagy a rögzített magyar/angol területi beállításból származik; nem a betűtípusonkénti kiosztásból. Az egyedi szimbólumok, formázás, mezők, változtatások és az eredeti jelentés nem igazolt. A hiányzó vagy nem értelmezhető bájtokat külön jelöljük; ez nem javított eredeti DOC.".into());
        evidence.encoding_basis = slots.protect(
            match evidence.encoding_basis.as_str() {
                "explicit_FIB_EastEuropean_charset" => {
                    "rögzített közép-európai FIB-karakterkészlet"
                }
                "FIB_Hungarian_locale_fallback" => "magyar FIB-területi beállítás alapján",
                _ => "angol FIB-területi beállítás alapján",
            }
            .into(),
        );
    }
    let source = slots.protect(escaped(source));
    let sha = slots.protect(escaped(sha));
    let template = render(&masked, &source, &sha)?;
    slots.expand(&crate::edition_language::hungarian_markup(template))
}
