//! CLI routes for saved-image recovery. These never open a physical drive.

use std::path::{Path, PathBuf};

use serde_json::json;

use crate::{
    composite::{self, CompositeRequest, CompositeSource},
    fat12_recovery, imaging,
    manifest::{self, ManifestRequest},
    manual_recovery_import::{self, ManualRecoveryImportRequest},
    project::ProjectState,
    recovery_plan::{self, RecoveryAction},
    sector_recovery::{self, ReconstructionRequest},
};

use super::CliResponse;

fn readable_path(path: &Path) -> String {
    let value = path.to_string_lossy();
    if let Some(unc) = value.strip_prefix("\\\\?\\UNC\\") {
        format!("\\\\{unc}")
    } else {
        value.strip_prefix("\\\\?\\").unwrap_or(&value).to_owned()
    }
}

pub(super) fn run_advanced(
    positional: &[String],
    project: &ProjectState,
    cwd: &Path,
    json_output: bool,
    import_source: Option<&Path>,
    import_log: Option<&Path>,
    include_deleted: bool,
) -> Result<CliResponse, String> {
    if positional[1] == "queue" {
        let pending = recovery_plan::plan_project(&project.images_dir())?
            .into_iter()
            .filter(|plan| plan.action != RecoveryAction::Complete)
            .collect::<Vec<_>>();
        let raw = crate::flux_recovery::format_exceptions(project)?;
        return Ok(CliResponse {
            output: if json_output {
                json!({"project": project.root(), "queue": pending,"raw_format_exceptions":raw})
                    .to_string()
            } else if pending.is_empty() && raw.is_empty() {
                "No disks currently need recovery decisions.".to_owned()
            } else {
                let mut lines = pending
                    .iter()
                    .map(|plan| {
                        format!(
                            "{:03} | {:?} | {} bad sectors | {}",
                            plan.disk_number, plan.action, plan.best_bad_sectors, plan.reason
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                for result in &raw {
                    if !lines.is_empty() {
                        lines.push('\n');
                    }
                    lines.push_str(&format!(
                        "{:03} | RAW-ONLY FORMAT EXCEPTION | sector counts unknown | {}",
                        result.disk,
                        result.provenance.display()
                    ));
                }
                lines
            },
            exit_code: if pending.is_empty() && raw.is_empty() {
                0
            } else {
                3
            },
        });
    }

    if positional[1] == "extract" && positional[2] == "all" {
        if !include_deleted {
            return Err("Use extract all for normal live files, or recovery extract all --include-deleted for separate forensic candidates".into());
        }
        let disks = imaging::load_project_statistics(&project.images_dir())?.disks;
        let mut recovered = Vec::new();
        let mut refused = Vec::new();
        let mut lines = Vec::new();
        for (index, disk) in disks.iter().enumerate() {
            crate::cancellation::check()?;
            let number = disk.disk_number;
            eprintln!(
                "[FORENSIC] {}/{}: saved disk {number:03}",
                index + 1,
                disks.len()
            );
            let attempts = imaging::load_attempts_for_disk(&project.images_dir(), number)?;
            let attempt = imaging::best_attempt(&attempts).ok_or("Disk has no saved images")?;
            match fat12_recovery::recover_deleted_attempt(
                &project.images_dir(),
                &project.extracted_dir(),
                &project.recovery_dir(),
                number,
                attempt,
                &|s| eprintln!("{s}"),
            ) {
                Ok(result) => {
                    lines.push(format!(
                        "{number:03}: {} forensic candidates{} | {}",
                        result.files,
                        if result.reused {
                            " (verified reuse)"
                        } else {
                            ""
                        },
                        result.output_directory.display()
                    ));
                    recovered.push(result);
                }
                Err(reason)
                    if reason.starts_with(
                        "Deleted-entry recovery needs an evidence-supported FAT12 layout;",
                    ) =>
                {
                    lines.push(format!(
                        "{number:03}: unsupported filesystem; no forensic files exported"
                    ));
                    refused.push(json!({"disk":number,"reason":reason}));
                }
                Err(error) => {
                    return Err(format!(
                        "Disk {number:03}: {error}; completed forensic generations preserved"
                    ));
                }
            }
        }
        let files: usize = recovered.iter().map(|r| r.files).sum();
        let exit_code = if disks.is_empty() { 0 } else { 3 };
        return Ok(CliResponse {
            output: if json_output {
                json!({"recovery":recovered,"refused":refused,"files":files,"disks":disks.len(),"physical_media_access":false,"default_delivery_changed":false}).to_string()
            } else {
                format!(
                    "{}\n{} forensic candidates across {} saved labels; {} unsupported layouts.\nSeparate Recovery folders only. Default live extraction, conversion and delivery are unchanged; no physical media accessed.",
                    lines.join("\n"),
                    files,
                    disks.len(),
                    refused.len()
                )
            },
            exit_code,
        });
    }
    let disk_number = positional[2]
        .parse::<u32>()
        .ok()
        .filter(|number| *number > 0)
        .ok_or("recovery command requires a positive disk number")?;
    match positional[1].as_str() {
        "extract" | "documents" => {
            let attempts = imaging::load_attempts_for_disk(&project.images_dir(), disk_number)?;
            // A targeted saved-disk operation must not hash/decompress every
            // other label first. The same verified selection policy is applied
            // to this disk's complete attempt set, including explicit selection.
            let attempt = imaging::best_attempt(&attempts).ok_or("Disk has no saved images")?;
            let progress = |s: &str| eprintln!("{s}");
            let service = if include_deleted {
                fat12_recovery::recover_deleted_attempt
            } else {
                fat12_recovery::recover_attempt
            };
            let result = service(
                &project.images_dir(),
                &project.extracted_dir(),
                &project.recovery_dir(),
                disk_number,
                attempt,
                &progress,
            )?;
            if include_deleted {
                return Ok(CliResponse {
                    output: if json_output {
                        json!({"recovery":result,"physical_media_access":false,"default_delivery_changed":false}).to_string()
                    } else {
                        format!(
                            "Disk {disk_number:03}: {} forensic deleted/unallocated candidates{} ({} surviving-chain files; {} validated signature candidates). {} entries examined; {} skipped. Unallocated search: {} regions / {} bytes.\nFolder: {}\nReport: {}\nWARNING: {}\nDefault live extraction, conversion and delivery are unchanged; no physical media accessed.",
                            result.files,
                            if result.reused {
                                " (verified result reused)"
                            } else {
                                ""
                            },
                            result.deleted_surviving_chain_files,
                            result.carved_files,
                            result.deleted_entries_examined,
                            result.skipped_entries,
                            result.unallocated_regions_scanned,
                            result.unallocated_bytes_scanned,
                            result.output_directory.display(),
                            result.report_path.display(),
                            result
                                .deleted_warning
                                .as_deref()
                                .unwrap_or("Historical authenticity remains unverified")
                        )
                    },
                    exit_code: 3,
                });
            }
            if positional[1] == "documents" {
                return Ok(CliResponse {
                    output: if json_output {
                        json!({"document_salvage":result.document_salvage,"rtf_salvage":result.rtf_salvage,"native_recovery":result,"physical_media_access":false,"repaired_originals":0}).to_string()
                    } else {
                        let word = result.document_salvage.as_ref().map_or_else(
                            || if result.rtf_salvage.is_none() { format!("Disk {disk_number:03}: no eligible incomplete .doc/.dot/.rtf candidates. Native report: {}. No original repaired or physical media accessed.",result.report_path.display()) } else { String::new() },
                            |s| format!("Disk {disk_number:03}: {} documents with readable text; {} UTF-8 segments / {} character positions; {} missing positions; {} refused documents.\nWord text engine v{}: {} selectively mapped containers; {} readable HTML editions.\n{}Folder: {}\nReport: {}\nFORENSIC TEXT ONLY: HTML editions show explicit gaps, not repaired DOCs, original replacements, formatting or whole-file completeness.",s.documents_with_text,s.text_segments,s.recovered_character_positions,s.missing_character_positions,s.refused_documents,s.engine_version,s.selectively_mapped_documents,s.readable_editions,s.readable_edition_paths.iter().map(|p| format!("Open readable edition: {}\n",readable_path(p))).collect::<String>(),readable_path(&s.output_directory),readable_path(&s.report_path))
                        );
                        let rtf = result.rtf_salvage.as_ref().map_or(String::new(),|s|format!("\nDisk {disk_number:03}: RTF prefix text engine v{}: {} documents with text / {} readable UTF-16 positions / {} separate text segments / {} uninterpreted symbol glyphs. Remaining text length UNKNOWN; no state joined across holes.\n{}Folder: {}\nReport: {}\nFORENSIC PREFIX ONLY: generated text/HTML, not repaired RTFs or whole files.",s.engine_version,s.documents_with_text,s.readable_utf16_positions,s.text_segments,s.unsupported_font_glyphs,s.readable_edition_paths.iter().map(|p|format!("Open readable edition: {}\n",readable_path(p))).collect::<String>(),readable_path(&s.output_directory),readable_path(&s.report_path)));
                        let editable = result
                            .editable_editions
                            .iter()
                            .flat_map(|e| e.paths.iter())
                            .map(|p| {
                                format!("\nOpen editable recovery edition: {}", readable_path(p))
                            })
                            .collect::<String>();
                        format!("{word}{rtf}{editable}\nEditable editions contain only verified recovered text and explicit gaps; no original container or formatting repaired.").trim().to_string()
                    },
                    exit_code: 3,
                });
            }
            let inventory = manifest::build_manifest(
                &ManifestRequest {
                    extracted_root: project.extracted_dir(),
                    images_directory: project.images_dir(),
                    reports_directory: project.reports_dir(),
                },
                &|s| eprintln!("{s}"),
            )?;
            Ok(CliResponse {
                output: if json_output {
                    json!({"recovery":result,"manifest":inventory.path,"physical_media_access":false}).to_string()
                } else {
                    format!(
                        "Disk {disk_number:03}: {} payloads recovered{} ({} validated signature/fragment candidates); {} entries skipped; {} validated long names; {} short-name fallbacks.\nLayout: {}{}{}{}{}{}{}\nFolder: {}\nReport: {}\nDisk/filesystem completeness remains unverified; no physical media accessed.",
                        result.files,
                        if result.reused {
                            " (verified result reused)"
                        } else {
                            ""
                        },
                        result.carved_files,
                        result.skipped_entries,
                        result.validated_long_names,
                        result.name_fallbacks,
                        result.layout_method,
                        result
                            .layout_warning
                            .as_ref()
                            .map_or(String::new(), |warning| format!("\nWARNING: {warning}")),
                        result
                            .carving_warning
                            .as_ref()
                            .map_or(String::new(), |warning| format!(
                                "\nSIGNATURE WARNING: {warning}{}",
                                if result.carving_limits_reached {
                                    " Work ceiling reached; search not exhaustive."
                                } else {
                                    ""
                                }
                            )),
                        result.fragments.as_ref().map_or(String::new(), |f| format!("\nRaw partial-file evidence: {} fragments / {} bytes (NOT complete files). Report: {}", f.files, f.bytes, f.report_path.display())),
                        result.document_salvage.as_ref().map_or(String::new(), |s| format!("\nWord text salvage: {} segments / {} readable character positions (NOT repaired DOC files). Report: {}",s.text_segments,s.recovered_character_positions,s.report_path.display())),
                        result.rtf_salvage.as_ref().map_or(String::new(),|s|format!("\nRTF prefix text: {} readable UTF-16 positions; remainder unknown (NOT repaired RTF files). Report: {}",s.readable_utf16_positions,s.report_path.display())),
                        if result.reconstructed_directories > 0 || result.fragmented_parents_with_candidates > 0 { format!("\nLost-directory roots: {}; missing-link candidate parents: {} ({} with competing alternatives). WARNING: original directory parent/name/ownership and fragment-tail association remain unknown; candidates are non-authoritative.", result.reconstructed_directories, result.fragmented_parents_with_candidates, result.ambiguous_fragmented_parents) } else { String::new() },
                        result.output_directory.display(),
                        result.report_path.display()
                    )
                },
                exit_code: 3,
            })
        }
        "composite" | "crc-composite" => {
            let attempts = imaging::load_attempts_for_disk(&project.images_dir(), disk_number)?;
            for attempt in &attempts {
                attempt.require_legacy_sector_binding()?;
            }
            if attempts.len() < 2 {
                return Err("Composite requires at least two saved attempts".to_owned());
            }
            if attempts
                .iter()
                .any(|attempt| attempt.bad_sectors.is_empty())
            {
                return Err("A clean attempt already exists; composite is unnecessary".to_owned());
            }
            let sources = attempts
                .iter()
                .map(|attempt| {
                    Ok(CompositeSource {
                        attempt_number: attempt.attempt_number,
                        image_path: recovery_plan::resolve_image_path(
                            &project.images_dir(),
                            &attempt.image_file,
                        )?,
                        expected_sha256: (!attempt.sha256.is_empty())
                            .then(|| attempt.sha256.clone()),
                        total_sectors: attempt.total_sectors,
                        bad_sectors: attempt.bad_sectors.clone(),
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            let crc_proof = if positional[1] == "crc-composite" {
                let proof = crate::flux_crc::inspect_owned(project, disk_number)?;
                if proof["all_reported_good_bytes_independently_validated"] != true {
                    return Err("Independent flux CRC gate refused: unconfirmed/conflicting GW sectors; no composite created".into());
                }
                let mut flux_count = 0;
                for attempt in &attempts {
                    crate::sector_inspection::regular(&attempt.metadata_path, false)?;
                    if std::fs::metadata(&attempt.metadata_path)
                        .map_err(|e| e.to_string())?
                        .len()
                        > 1024 * 1024
                    {
                        return Err("Strict CRC source metadata exceeds bound".into());
                    }
                    let metadata: serde_json::Value = serde_json::from_slice(
                        &std::fs::read(&attempt.metadata_path).map_err(|e| e.to_string())?,
                    )
                    .map_err(|e| e.to_string())?;
                    if metadata["source_backend"] == "offline-recovery-derived" {
                        return Err("Strict CRC composite accepts original USB attempts and the independently verified current GW catalog image; offline inferred sources are not admitted".into());
                    }
                    if metadata["source_backend"] == "greaseweazle-derived"
                        || metadata.get("flux_provenance").is_some()
                    {
                        flux_count += 1;
                        if metadata["sha256"] != proof["image_sha256"]
                            || metadata["disk_number"] != disk_number
                        {
                            return Err("CRC proof does not bind every selected GW catalog image; no composite created".into());
                        }
                    }
                }
                if flux_count == 0 {
                    return Err("Strict CRC composite requires a committed, independently verified GW source".into());
                }
                Some(proof)
            } else {
                None
            };
            let result = composite::run_composite(
                &CompositeRequest {
                    images_directory: project.images_dir(),
                    recovery_root: project.recovery_dir(),
                    disk_number,
                    sources,
                },
                &|stage| eprintln!("{stage}"),
            )?;
            let crc_sidecar = if let (Some(proof), Some(provenance)) =
                (&crc_proof, &result.provenance_path)
            {
                let value = json!({"schema_version":1,"scope":"independent_gw_donor_crc_gate_not_USB_crc_or_semantic_certification",
                    "composite_sha256":result.derived_sha256,"composite_provenance_sha256":crate::conversion::sha256_file(provenance)?,"proof":proof});
                let bytes = serde_json::to_vec_pretty(&value).map_err(|e| e.to_string())?;
                let parent = provenance
                    .parent()
                    .ok_or("Missing composite parent")?
                    .canonicalize()
                    .map_err(|e| e.to_string())?;
                let directory = parent.join("CRC");
                if !directory.try_exists().map_err(|e| e.to_string())? {
                    std::fs::create_dir(&directory).map_err(|e| e.to_string())?;
                }
                crate::sector_inspection::regular(&directory, true)?;
                if directory
                    .canonicalize()
                    .map_err(|e| e.to_string())?
                    .parent()
                    != Some(parent.as_path())
                {
                    return Err("Composite CRC output escapes recovery directory".into());
                }
                let path = directory.join(provenance.file_name().ok_or("Invalid composite name")?);
                match std::fs::symlink_metadata(&path) {
                    Ok(_) => {
                        crate::sector_inspection::regular(&path, false)?;
                        if std::fs::read(&path).map_err(|e| e.to_string())? != bytes {
                            return Err(
                                "Immutable composite CRC proof changed; existing evidence retained"
                                    .into(),
                            );
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        use std::io::Write;
                        let partial = path.with_extension(format!(
                            "{}-{}.partial",
                            std::process::id(),
                            crate::external_tools::current_unix_ms()
                        ));
                        let mut file = std::fs::OpenOptions::new()
                            .create_new(true)
                            .write(true)
                            .open(&partial)
                            .map_err(|e| e.to_string())?;
                        file.write_all(&bytes)
                            .and_then(|_| file.sync_all())
                            .map_err(|e| e.to_string())?;
                        drop(file);
                        crate::flux_recovery::publish_image_no_replace(&partial, &path)?;
                    }
                    Err(e) => return Err(e.to_string()),
                }
                Some(path)
            } else {
                None
            };
            Ok(CliResponse {
                output: if json_output {
                    json!({
                        "disk": disk_number, "base_attempt": result.base_attempt,
                        "derived_image": result.derived_image,
                        "derived_sha256": result.derived_sha256,
                        "provenance": result.provenance_path,
                        "reused": result.reused,
                        "replacements": result.replacements,
                        "unresolved_bad_sectors": result.unresolved_bad_sectors,
                        "independent_crc_proof":crc_proof,"crc_sidecar":crc_sidecar
                    })
                    .to_string()
                } else {
                    format!(
                        "Disk {disk_number:03}: {} composite, {} sectors replaced, {} unresolved.\nImage: {}",
                        if result.reused { "reused" } else { "derived" },
                        result.replacements.len(),
                        result.unresolved_bad_sectors.len(),
                        result
                            .derived_image
                            .as_ref()
                            .map(|path| path.display().to_string())
                            .unwrap_or_else(|| "none".to_owned())
                    )
                },
                exit_code: if result.unresolved_bad_sectors.is_empty() {
                    0
                } else {
                    3
                },
            })
        }
        "fat" => {
            let attempts = imaging::load_attempts_for_disk(&project.images_dir(), disk_number)?;
            let attempt = attempts
                .last()
                .ok_or_else(|| format!("No saved disk {disk_number:03} in this project"))?;
            attempt.require_legacy_sector_binding()?;
            if attempt.bad_sectors.is_empty() {
                return Err("Mirrored FAT reconstruction requires bad sectors".to_owned());
            }
            let result = sector_recovery::run_reconstruction(
                &ReconstructionRequest {
                    image_path: recovery_plan::resolve_image_path(
                        &project.images_dir(),
                        &attempt.image_file,
                    )?,
                    expected_sha256: (!attempt.sha256.is_empty()).then(|| attempt.sha256.clone()),
                    recovery_root: project.recovery_dir(),
                    disk_number,
                    attempt_number: attempt.attempt_number,
                    bad_sectors: attempt.bad_sectors.clone(),
                },
                &|stage| eprintln!("{stage}"),
            )?;
            Ok(CliResponse {
                output: if json_output {
                    json!({
                        "disk": disk_number, "source_image": result.source_image,
                        "source_sha256": result.source_sha256,
                        "derived_image": result.derived_image,
                        "derived_sha256": result.derived_sha256,
                        "provenance": result.provenance_path,
                        "filesystem": result.filesystem,
                        "reused": result.reused,
                        "reconstructed": result.reconstructed,
                        "unresolved_bad_sectors": result.unresolved_bad_sectors
                    })
                    .to_string()
                } else {
                    format!(
                        "Disk {disk_number:03}: {} FAT-derived image, {} sectors reconstructed, {} unresolved.\nImage: {}",
                        if result.reused { "reused" } else { "new" },
                        result.reconstructed.len(),
                        result.unresolved_bad_sectors.len(),
                        result
                            .derived_image
                            .as_ref()
                            .map(|path| path.display().to_string())
                            .unwrap_or_else(|| "none".to_owned())
                    )
                },
                exit_code: if result.unresolved_bad_sectors.is_empty() {
                    0
                } else {
                    3
                },
            })
        }
        "import" => {
            let source = resolve_external(cwd, import_source.ok_or("--source DIR is required")?);
            let log = resolve_external(cwd, import_log.ok_or("--dmde-log FILE is required")?);
            let result = manual_recovery_import::import_manual_recovery(
                &ManualRecoveryImportRequest {
                    source_directory: source,
                    dmde_log_path: log,
                    extracted_root: project.extracted_dir(),
                    recovery_root: project.recovery_dir(),
                    disk_number,
                },
                &|stage| eprintln!("{stage}"),
            )?;
            let manifest = manifest::build_manifest(
                &ManifestRequest {
                    extracted_root: project.extracted_dir(),
                    images_directory: project.images_dir(),
                    reports_directory: project.reports_dir(),
                },
                &|stage| eprintln!("{stage}"),
            )?;
            // The imported managed inventory is already the new extraction state.
            // Refresh integrity/report association immediately, without launching
            // Office or treating a legacy manual folder as verified recovery.
            let audit_refresh = {
                let _snapshot = crate::project_work::snapshot(project.root())?;
                let mut audit = crate::audit::run_audit(project, &|s| eprintln!("{s}"))?;
                let report = crate::final_report::export(
                    project,
                    &audit,
                    crate::project_settings::language(project)?,
                )?;
                crate::final_report::reconcile_audit(&mut audit, &report);
                json!({"audit_json":audit.json_path,"audit_csv":audit.csv_path,"workbook":report.workbook,"attention":audit.attention_disks,"customer_delivery_certified":false})
            };
            Ok(CliResponse {
                output: if json_output {
                    json!({
                        "disk": disk_number, "output": result.output_directory,
                        "evidence": result.evidence_directory,
                        "copied_log": result.copied_log_path,
                        "import_manifest": result.manifest_path,
                        "project_manifest": manifest.path,
                        "audit_refresh":audit_refresh,
                        "files": result.file_count, "bytes": result.total_bytes,
                        "customer_delivery_certified": false
                    })
                    .to_string()
                } else {
                    format!(
                        "Disk {disk_number:03}: imported {} files ({} bytes).\nEvidence: {}\nProject manifest: {}\nIntegrity audit/report refreshed automatically; legacy recovery remains attention, not certified.",
                        result.file_count,
                        result.total_bytes,
                        result.evidence_directory.display(),
                        manifest.path.display()
                    )
                },
                exit_code: 3,
            })
        }
        _ => Err("Unsupported recovery command".to_owned()),
    }
}

fn resolve_external(cwd: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn fixture_root(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "fluxvault-cli-{label}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn composite_route_is_repeatable_and_preserves_saved_attempts() {
        let root = fixture_root("composite");
        let project = ProjectState::create_without_session(root.clone()).unwrap();
        let mut first = vec![0u8; 3 * 512];
        let mut second = first.clone();
        first[2 * 512..].fill(0x22);
        second[512..2 * 512].fill(0x11);
        for (number, bytes, bad_lba) in [(1, first.clone(), 1), (2, second.clone(), 2)] {
            let image = project
                .images_dir()
                .join(format!("001_attempt_{number:03}.img"));
            let log = project
                .logs_dir()
                .join(format!("001_attempt_{number:03}.log"));
            let hash = format!("{:x}", Sha256::digest(&bytes));
            fs::write(&image, &bytes).unwrap();
            fs::write(&log, format!(
                "BEGIN | disk=001 | attempt={number:03}\nGEOMETRY | cylinders=1 | heads=1 | sectors_per_track=3 | bytes_per_sector=512 | total_sectors=3 | total_bytes=1536\nBAD_SECTOR | LBA={bad_lba} | zero_filled=true\nEND | status=PARTIAL | bad_sectors=1 | retry_recovered=0 | bytes=1536 | sha256={hash}\n"
            )).unwrap();
            let metadata = serde_json::json!({
                "fluxvault_version": "0.1.0", "status": "PARTIAL",
                "disk_number": 1, "attempt_number": number,
                "source_backend": "synthetic-test", "source_device": "none",
                "image_file": image, "log_file": log,
                "timestamp_unix_ms": number,
                "geometry": {"cylinders": 1, "heads": 1, "sectors_per_track": 3,
                    "bytes_per_sector": 512, "total_bytes": 1536, "format_guess": "fixture"},
                "sector_retries": 0, "total_sectors": 3, "bytes_written": 1536,
                "retry_recovered_sectors": 0, "bad_sector_count": 1,
                "bad_sectors": [{"lba": bad_lba, "cylinder": 0, "head": 0,
                    "sector": bad_lba + 1}],
                "sha256": hash,
            });
            fs::write(
                project
                    .images_dir()
                    .join(format!("001_attempt_{number:03}.json")),
                serde_json::to_vec(&metadata).unwrap(),
            )
            .unwrap();
        }
        let queue = run_advanced(
            &["recovery".to_owned(), "queue".to_owned()],
            &project,
            &root,
            true,
            None,
            None,
            false,
        )
        .unwrap();
        assert_eq!(queue.exit_code, 3);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&queue.output).unwrap()["queue"][0]["disk_number"],
            1
        );
        let args = [
            "recovery".to_owned(),
            "composite".to_owned(),
            "1".to_owned(),
        ];
        let first_run = run_advanced(&args, &project, &root, true, None, None, false).unwrap();
        let first_json: serde_json::Value = serde_json::from_str(&first_run.output).unwrap();
        assert_eq!(first_run.exit_code, 0);
        assert_eq!(first_json["replacements"].as_array().unwrap().len(), 1);
        assert_eq!(first_json["reused"], false);
        let second_run = run_advanced(&args, &project, &root, true, None, None, false).unwrap();
        let second_json: serde_json::Value = serde_json::from_str(&second_run.output).unwrap();
        assert_eq!(second_json["reused"], true);
        assert_eq!(first_json["derived_image"], second_json["derived_image"]);
        assert_eq!(
            fs::read(project.images_dir().join("001_attempt_001.img")).unwrap(),
            first
        );
        assert_eq!(
            fs::read(project.images_dir().join("001_attempt_002.img")).unwrap(),
            second
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn dmde_import_route_preserves_external_source_and_refuses_overwrite() {
        let root = fixture_root("import");
        let project = ProjectState::create_without_session(root.join("project")).unwrap();
        let source = root.join("external-recovery");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("recovered.txt"), b"evidence").unwrap();
        let log = root.join("copy.log");
        fs::write(&log, b"START 2026-09-22 12:00:00.000\nlogsec=512\nC 1 > > 0 : 1\nSTOP 2026-09-22 12:01:00.000\n").unwrap();
        let args = ["recovery".to_owned(), "import".to_owned(), "7".to_owned()];
        let result = run_advanced(
            &args,
            &project,
            &root,
            true,
            Some(&source),
            Some(&log),
            false,
        )
        .unwrap();
        let output: serde_json::Value = serde_json::from_str(&result.output).unwrap();
        assert_eq!(result.exit_code, 3);
        assert_eq!(output["files"], 1);
        assert!(Path::new(output["audit_refresh"]["audit_json"].as_str().unwrap()).is_file());
        assert!(Path::new(output["audit_refresh"]["workbook"].as_str().unwrap()).is_file());
        assert_eq!(
            output["audit_refresh"]["customer_delivery_certified"],
            false
        );
        assert!(Path::new(output["project_manifest"].as_str().unwrap()).is_file());
        assert!(
            run_advanced(
                &args,
                &project,
                &root,
                true,
                Some(&source),
                Some(&log),
                false
            )
            .is_err()
        );
        assert_eq!(fs::read(source.join("recovered.txt")).unwrap(), b"evidence");
        fs::remove_dir_all(root).unwrap();
    }
}
