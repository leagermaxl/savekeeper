//! NFR-13-01: a plan for 100,000 entries takes at most 10 s without hashes. Prints the time:
//! `cargo test -p sk-restore --release -- --ignored --nocapture speed`.

use super::*;

const FINDINGS: usize = 100;
const FILES: usize = 1000;

#[test]
#[ignore = "prints a time, checks nothing"]
fn speed_of_100k_entries() {
    let mut pc = Pc::new();
    pc.manifest["findings"] = json!([]);
    let mut opts = PlanOptions::default();
    for finding in 0..FINDINGS {
        let finding = format!("{finding:016}");
        pc.finding(&finding, &format!(r"{{DOCUMENTS}}\{finding}"));
        for file in 0..FILES {
            pc.entry(
                &finding,
                "file",
                &format!("{}/{file}.txt", file / 20),
                "saved",
            );
        }
    }
    // All findings meet the same existing files, so 1000 of them are enough.
    for file in 0..FILES {
        pc.put(
            &format!("{}/{file}.txt", file / 20),
            "other content",
            Duration::ZERO,
        );
    }
    let backup = pc.open();
    for name in ["nothing exists", "every file exists"] {
        let start = std::time::Instant::now();
        let plan = pc.try_plan(&backup, &opts).unwrap();
        println!("{name}: {:?}", start.elapsed());
        println!("{:?}", plan.totals);
        for finding in &plan.findings {
            opts.alt_roots.insert(finding.id.clone(), pc.at(""));
        }
    }
}
