# Before the 136 disks leave — November 9, 2026

Requested October 31: improve recovery before the original **136 floppies leave November 9**; **22 incoming disks** are a separate new job. Preserve the existing 136 project/captures and old ZIP. Saved-image recovery can continue after handoff; new physical evidence cannot be acquired after the disks leave.

The development engine has already refreshed the modern 136 project without rescanning: four extra source-mapped document parts / 385 positions, with ordinary extraction/conversion/audit counts unchanged. See [measured recovery and safety limits](../recovery/DEEP_RECOVERY.md#additional-document-parts-and-editable-control-notices--2026-10-31).

## Physical opportunities, not recovery guarantees

**November 1 operator correction:** prioritize extracting the existing GW evidence, not more routine rereads. The six confirmed rereads of 123/017/022/040/066/027 all reproduced their previous image hashes and unresolved maps exactly, with zero additional recovered sectors. **125 was not read; the planned 128 read was cancelled.** No more physical reads are scheduled. The table below is a historical opportunity list, not a request to feed disks; reconsider a specific read only when saved-data analysis demonstrates a concrete need.

Saved-only `recovery impact all --json` inspected all 136 selected images with no refusals or writes. Its live-chain scope reports 86 problem-sector records, 13 known files with problem dependencies, 16 incomplete/ambiguous files and one unknown-filesystem disk. The 86 includes two confirmed cross-reader conflicts on 133; it is **not 86 newly measured unreadable sectors**. The impact report's 25 attention labels differ from the broader audit's 29; they measure different scopes.

If time allows another read-only session, prioritize actual file/metadata dependencies rather than scan the entire collection again:

| Group | Customer labels | Reason / limits |
| --- | --- | --- |
| Small unresolved sets touching known files | **123, 017, 022, 040** | 1/1/2/2 problem sectors respectively, each with a mapped file dependency. 022 is a partial RTF, 040 a JPEG. Text salvage does not make the original files whole. These disks already had bounded GW attempts; another read may not help. |
| Several affected document files | **066, 027** | Four problem sectors each; three known dependent files on 066, one on 027. |
| Directory metadata / unknown names | **125, 128, 120, 121, 132** | Respectively 4/1/6/8/8 recorded directory gaps. Hidden names/files may remain unknown; no invented missing-file count or promised yield. Derived selected images do not establish that no raw capture exists. |
| Larger known document damage | **033, 052** | Nine/eight problem sectors; two/one affected files. New readable sections are preserved, but formatting/objects/other bytes can remain missing. |
| Separate identity/content-version case | **133** | Two **disputed readable** sectors, not ordinary unreadable holes. Keep both observed versions and do not automatically declare a byte winner. |
| Lower immediate priority | **012, 032, 046, 059, 092, 131** | No known live-file dependency was found for the problem sectors. This is not proof those bytes are unused/harmless; directory/unknown allocation limits still apply. |

024's allocation/size contradiction, 077's ambiguous record and 078's OS metadata issue do not become read errors merely because they retain attention. A reread is not a promised cure for logical damage. Source-backed intact files and already complete text remain usable alongside warnings.

Do not blindly run `greaseweazle recover N` on a completed old recovery job expecting a new physical pass: verified saved work may be reused. Prepare an isolated reread fixture retaining the **actual customer labels**, confirm each insertion/open protection hole, and explicitly collect new evidence there. Never relabel a capture, reset the old catalog or launch competing readers. No reread was performed for this October 31 saved-only work.

## Incoming 22 and final customer handoff

- Use a **new project** for the 22 incoming disks, not the 136-disk project. Qualified single-GW production is the simple default; optional USB+GW remains separate. Keep its numbering/physical labels unambiguous.
- For the existing 136, review the new recovery editions, finish any useful bounded rereads, then use **`fv finish`** from the idle project with the validated newer build. This produces a new root ZIP/index/front reports while preserving old editions. **`fv package verify`** independently checks the resulting archival snapshot.
- Hungarian customer output remains default; the operator CLI remains English. Keep real partial/unknown warnings. A verified archive is not a claim that all original content has been recovered.

Evidence: `Recovery-20261031/PreDeparture-Impact.json` in the chat workspace; source project `C:\Users\User\Desktop\FluxVault-Test\Customer-136-Dual-20261010`. Rankings above are transparent operator priorities, not statistical success predictions or an automatic scheduled scan.
