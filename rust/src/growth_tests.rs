use super::*;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "opt-{name}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    dir
}
fn sizes(rows: &[(&str, u64)]) -> Sizes {
    rows.iter().map(|(k, n)| (k.to_string(), *n)).collect()
}
fn day(d: u64, free: u64, folder: Option<u64>) -> Day {
    Day {
        time: d * 86400 + 5,
        free,
        folder,
    }
}

#[test]
fn drill_stops_where_growth_spreads() {
    let none = BTreeSet::new();
    let old = sizes(&[("a", 10), (r"a\b", 5), ("c", 9), ("ab", 1)]);
    let new = sizes(&[
        ("a", 110),
        (r"a\b", 95),
        (r"a\b\x", 45),
        (r"a\b\y", 45),
        ("ab", 1),
        (r"ab\b", 1),
        ("c", 4),
    ]);
    assert_eq!(drill(&old, &new, 0, &none), vec![(90, r"a\b".into(), 90)]);
    assert_eq!(drill(&new, &old, 0, &none), vec![(5, "c".into(), 100)]);
    // An omitted folder may have held up to the floor.
    assert_eq!(
        drill(&Sizes::new(), &sizes(&[("n", 50)]), 40, &none),
        vec![(10, "n".into(), 100)]
    );
    assert!(drill(&Sizes::new(), &sizes(&[("n", 50)]), u64::MAX, &none).is_empty());
}
#[test]
fn drill_skips_only_paths_with_changed_access() {
    let old = sizes(&[("a", 10), (r"a\b", 5), (r"a\c", 5), ("ab", 1)]);
    let new = sizes(&[("a", 900), (r"a\b", 800), (r"a\c", 100), ("ab", 3)]);
    let skip = [r"a\b\secret".to_string()].into();
    assert_eq!(
        drill(&old, &new, 0, &skip),
        vec![(95, r"a\c".into(), 100), (2, "ab".into(), 100)]
    );
    // The root itself became unreadable.
    assert!(drill(&old, &new, 0, &[String::new()].into()).is_empty());
}
#[test]
fn folder_budget_keeps_largest_and_reports_floor() {
    let all = sizes(&[("a", 1), ("b", 30), ("c", 20)]);
    assert_eq!(bounded(&all, 2, 9999), (sizes(&[("b", 30), ("c", 20)]), 1));
    assert_eq!(bounded(&all, 9, 30), (sizes(&[("b", 30)]), 20));
    assert_eq!(bounded(&all, 9, 9999), (all.clone(), 0));
}
#[test]
fn daily_series_is_bounded_and_keeps_folder_total() {
    let mut days = vec![];
    for d in 0..200 {
        days = daily(&days, day(d, 1000 - d, Some(d))).unwrap();
    }
    assert_eq!(days.len(), DAYS);
    assert_eq!(days[0].time / 86400, 110);
    let mut later = day(199, 7, None);
    later.time += 60;
    let same = daily(&days, later).unwrap();
    assert_eq!(same.len(), DAYS);
    assert_eq!(same.last().unwrap().folder, Some(199));
    assert_eq!(same.last().unwrap().free, 7);
    assert!(daily(&same, day(198, 0, None)).is_none());
}
#[test]
fn trajectory_reports_only_measured_spans() {
    assert!(trajectory(&[day(1, 5, None)]).contains("um dia"));
    let text = trajectory(&[
        day(10, 900, Some(10)),
        day(12, 500, None),
        day(40, 450, Some(60)),
    ]);
    assert!(text.contains("Em 30 dia(s), 3 com medição"), "{text}");
    assert!(text.contains("-450.0 B") && text.contains("esta pasta: +50.0 B"));
    assert!(text.contains("-400.0 B, há 28 a 30 dia(s)"), "{text}");
    assert_eq!(text.matches("com medição").count(), 1);
}
#[test]
fn writers_ignore_reused_and_unknown_processes() {
    let w = |rows: &[(u32, u64, u64)]| -> Writers {
        rows.iter()
            .map(|(pid, born, n)| (*pid, (*born, format!("p{pid}"), *n)))
            .collect()
    };
    let old = w(&[(1, 10, 100), (2, 10, 100), (3, 10, 50)]);
    let new = w(&[
        (1, 10, 150),
        (2, 60, 70),
        (3, 10, 50),
        (4, 20, 999),
        (5, 51, 5),
    ]);
    let rows: Vec<_> = written(&old, &new, 50)
        .into_iter()
        .map(|r| (r.0, r.1))
        .collect();
    assert_eq!(rows, vec![(70, 2), (50, 1), (5, 5)]);
}
#[test]
fn detail_round_trip_and_malformed_files() {
    let dir = temp("detail");
    let file = dir.join("x.v3");
    let d = Detail {
        stamp: 9,
        started: 8,
        floor: 7,
        days: vec![day(1, 2, None), day(3, 4, Some(5))],
        files: [(1, (2, 3))].into(),
        folders: sizes(&[(r"a\b", 4)]),
        blocked: [r"x\y".to_string()].into(),
    };
    write(&file, "h", &d).unwrap();
    assert_eq!(read(&file, "h").unwrap(), d);
    for bad in [
        "z\nT\t1\t1\t0\nA\t1\t1\t-\n",
        "h\n",
        "h\nT\t1\t1\n",
        "h\nT\t1\t1\t0\nA\t1\t1\t-\nA\t2\t1\t-\n",
        "h\nT\t1\t1\t0\nA\t1\t1\t-\nP\t1\ta\nP\t1\ta\n",
        "h\nT\t1\t1\t0\nA\t1\t1\t-\t3\n",
        "h\nT\t1\t1\t0\nA\t1\t1\t-",
    ] {
        fs::write(&file, bad).unwrap();
        assert!(read(&file, "h").is_err(), "{bad}");
    }
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn partial_analysis_still_locates_growth() {
    let base = temp("growth-partial");
    let history = base.join("history");
    let root = checked_dir(&base, false).unwrap().join("input");
    fs::create_dir_all(root.join(r"a\b")).unwrap();
    let run = |bytes: usize| {
        fs::write(root.join(r"a\b\f"), vec![0; bytes]).unwrap();
        let started = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let previous = open(&root, &history);
        let todo = vec![
            (root.clone(), ".".to_string()),
            (root.join("denied"), "denied".to_string()),
        ];
        let mode = Mode::Track(previous.since());
        let s = traverse(&root, &history, todo, 1, mode);
        assert_eq!(s.errors, 1);
        let mut text = String::new();
        monitor(&root, &history, &s, &mut text).unwrap();
        section(&root, &history, &s, previous, started, &mut text).unwrap();
        text
    };
    assert!(run(10).contains("começa na próxima"));
    let text = run(4106);
    assert!(
        text.contains("1 pasta(s) sem leitura, 0 com acesso diferente")
            && text.contains(r"+4.0 KiB   a\b"),
        "{text}"
    );
    fs::remove_dir_all(base).unwrap();
}
#[test]
fn open_growing_file_is_measured_before_it_closes() {
    let base = temp("growth-open");
    let root = checked_dir(&base, false).unwrap().join("input");
    let history = base.join("history");
    fs::create_dir_all(root.join(r"app\logs")).unwrap();
    let mut held = fs::File::create_new(root.join(r"app\logs\live.log")).unwrap();
    fs::write(root.join("stay.txt"), "abc").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    report(&root, &history);
    std::thread::sleep(std::time::Duration::from_millis(1100));
    held.write_all(&vec![7; 3 << 20]).unwrap();
    let text = report(&root, &history);
    assert!(
        text.contains(r"+3.0 MiB   app\logs   •   100% da variação de app"),
        "{text}"
    );
    assert!(
        text.contains(r"3.0 MiB   •   variação +3.0 MiB   •   app\logs\live.log"),
        "{text}"
    );
    assert!(text.contains("1 arquivo(s), 3.0 MiB no total"), "{text}");
    assert!(text.contains("Tamanho total da pasta: +3.0 MiB"), "{text}");
    drop(held);
    // Closing the file changes nothing that was already counted.
    let closed = report(&root, &history);
    assert!(
        !closed.contains("ONDE CRESCEU") && !closed.contains("ARQUIVOS ABERTOS"),
        "{closed}"
    );
    fs::remove_dir_all(base).unwrap();
}
#[test]
fn report_locates_growth_files_and_open_handles() {
    let base = temp("growth");
    let root = base.join("input");
    let history = base.join("history");
    let deep = root.join(r"app\data\cache\v1\blobs");
    fs::create_dir_all(&deep).unwrap();
    fs::write(root.join(r"app\keep.bin"), vec![1; 100]).unwrap();
    fs::write(deep.join("old.bin"), vec![1; 1000]).unwrap();
    let root = checked_dir(&root, false).unwrap();
    let first = report(&root, &history);
    assert!(first.contains("começa na próxima análise"), "{first}");
    assert!(first.contains("TRAJETÓRIA") && !first.contains("ONDE CRESCEU"));
    std::thread::sleep(std::time::Duration::from_millis(1100));
    fs::write(deep.join("old.bin"), vec![1; 3000]).unwrap();
    let mut held = fs::File::create_new(deep.join("new.log")).unwrap();
    held.write_all(&[2; 5000]).unwrap();
    held.sync_all().unwrap();
    let second = report(&root, &history);
    assert!(
        second.contains(r"+6.8 KiB   app\data\cache\v1   •   100% da variação de app"),
        "{second}"
    );
    assert!(
        second.contains(r"4.9 KiB   •   novo neste local   •   app\data\cache\v1\blobs\new.log")
    );
    assert!(
        second.contains(r"2.9 KiB   •   variação +2.0 KiB   •   app\data\cache\v1\blobs\old.bin")
    );
    assert!(!second.contains("novo neste local   •   app\\keep.bin"));
    assert!(second.contains("INDÍCIOS DE PROCESSO"), "{second}");
    assert!(
        second.contains(&format!("(PID {})", std::process::id())),
        "{second}"
    );
    drop(held);
    fs::remove_file(deep.join("new.log")).unwrap();
    let third = report(&root, &history);
    assert!(
        third.contains("ONDE DIMINUIU") && third.contains("-4.9 KiB"),
        "{third}"
    );
    // An altered detail file is preserved and the main history still works.
    let detail = paths(&root, &history).0;
    fs::write(&detail, "unexpected").unwrap();
    let kept = report(&root, &history);
    assert!(kept.contains("Arquivo preservado") && kept.contains("CRESCIMENTO"));
    assert_eq!(fs::read_to_string(&detail).unwrap(), "unexpected");
    // A detail from another analysis is never compared.
    fs::remove_file(&detail).unwrap();
    report(&root, &history);
    let saved = fs::read_to_string(&detail).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    report(&root, &history);
    fs::write(&detail, saved).unwrap();
    assert!(report(&root, &history).contains("começa na próxima análise"));
    fs::remove_dir_all(base).unwrap();
}
/// Metadata only. The history goes to the folder named by the environment.
#[test]
#[ignore = "mede uma pasta escolhida em OPTIMIZE_SCAN_ROOT"]
fn measure_selected_folder() {
    let var = |name| PathBuf::from(std::env::var_os(name).unwrap());
    let root = checked_dir(&var("OPTIMIZE_SCAN_ROOT"), false).unwrap();
    let history = var("OPTIMIZE_SCAN_HISTORY");
    let time = |mode| {
        let start = std::time::Instant::now();
        let todo = vec![(root.clone(), ".".to_string())];
        let s = traverse(&root, &history, todo, 4, mode);
        println!(
            "{:?} arquivos {} falhas {} pastas {}",
            start.elapsed(),
            s.files,
            s.errors,
            s.track.folders.len()
        );
    };
    time(Mode::Plain);
    time(Mode::Track(Some(1)));
    for _ in 0..2 {
        let start = std::time::Instant::now();
        let text = report(&root, &history);
        println!("relatório {:?}\n{text}", start.elapsed());
    }
}
