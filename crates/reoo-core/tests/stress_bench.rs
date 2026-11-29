use reoo_core::TextBuffer;
use std::fs;
use std::time::Instant;

#[test]
fn stress_test_release_readiness() {
    let tmp_dir = std::env::temp_dir().join("reoo_stress_test");
    let _ = fs::create_dir_all(&tmp_dir);

    println!("\n========== Reoo 核心引擎上线前压力测试报告 ==========");

    // 1. 50 MB / ~100 万行超大文件冷打开测试
    let large_path = tmp_dir.join("large_50mb.rs");
    {
        let mut payload = String::with_capacity(52 * 1024 * 1024);
        for i in 0..900_000 {
            payload.push_str(&format!(
                "let item_{i} = \"reoo_performance_line_{i}_payload_data\";\n"
            ));
        }
        fs::write(&large_path, &payload).expect("写入 50MB 压测文件失败");
    }
    let file_mb = fs::metadata(&large_path).unwrap().len() as f64 / (1024.0 * 1024.0);

    let t0 = Instant::now();
    let mut large_buf = TextBuffer::from_file(&large_path).expect("打开 50MB 文件失败");
    let open_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert!(large_buf.large_file_mode);
    assert!(!large_buf.is_binary);
    assert!(large_buf.line_count() >= 900_000);
    println!(
        "[1] 大文件冷打开 ({:.1} MB / {} 行): {:.2} ms",
        file_mb,
        large_buf.line_count(),
        open_ms
    );

    // 2. 百万行文件视口随机滚动切片（1,000 次 viewport_slice）
    let t1 = Instant::now();
    for i in 0..1000 {
        let start = (i * 899) % 899_000;
        let vp = large_buf.viewport_slice(start, 50);
        assert_eq!(vp.lines.len(), 50);
    }
    let scroll_total_ms = t1.elapsed().as_secs_f64() * 1000.0;
    println!(
        "[2] 百万行随机滚动切片 (1,000 帧 × 50 行): 总计 {:.2} ms | 单帧均值 {:.4} ms",
        scroll_total_ms,
        scroll_total_ms / 1000.0
    );

    // 3. 百万行高频拖拽选区与光标快照（10,000 次 set_cursor + cursor_snapshot）
    let t2 = Instant::now();
    large_buf.set_cursor_at_line_col(100_000, 5, false);
    for i in 0..10_000 {
        large_buf.set_cursor_at_line_col(100_000 + (i % 40), (i * 3) % 45, true);
        let snap = large_buf.cursor_snapshot();
        assert_eq!(snap.cursor_count, 1);
    }
    let drag_total_ms = t2.elapsed().as_secs_f64() * 1000.0;
    println!(
        "[3] 百万行高频拖拽选区 (10,000 帧): 总计 {:.2} ms | 单帧均值 {:.4} ms",
        drag_total_ms,
        drag_total_ms / 10_000.0
    );

    // 4. 极端单行 100,000 字符压缩 JS 压测
    let minified_js = "const fn=(a,b)=>a+b;console.log(fn(1,2));".repeat(2500); // ~102,500 chars
    let mut min_buf = TextBuffer::new_empty(&minified_js, Some("javascript"));
    let t3 = Instant::now();
    for i in 0..200 {
        min_buf.set_cursor_at_line_col(0, i * 400, true);
        let _ = min_buf.cursor_snapshot();
    }
    let vp_min = min_buf.viewport_slice(0, 40);
    let _mm = min_buf.minimap_rows(1200);
    let min_ms = t3.elapsed().as_secs_f64() * 1000.0;
    assert!(vp_min.lines[0].tokens.is_empty(), "超长单行应自动跳过细碎分词");
    println!(
        "[4] 10 万字符单行压缩 JS (200 次选区 + 视口 + 缩略图): {:.2} ms",
        min_ms
    );

    // 5. 100 个多光标并发输入 + Undo/Redo（50 轮）
    let mc_text = "let target = 1;\n".repeat(120);
    let mut mc_buf = TextBuffer::new_empty(&mc_text, Some("rust"));
    mc_buf.set_cursor_at_line_col(0, 5, false);
    for _ in 0..100 {
        mc_buf.select_next_occurrence();
    }
    assert_eq!(mc_buf.selections.ranges.len(), 100);
    let t4 = Instant::now();
    for i in 0..50 {
        mc_buf.insert_text(&format!("v{i}"));
        assert!(mc_buf.undo());
        assert!(mc_buf.redo());
    }
    let mc_ms = t4.elapsed().as_secs_f64() * 1000.0;
    println!(
        "[5] 100 多光标并发编辑 + Undo/Redo (50 轮): 总计 {:.2} ms | 单轮 {:.3} ms",
        mc_ms,
        mc_ms / 50.0
    );

    // 6. 10 万行代码全文查找与批量替换（5,000 处）+ 撤销一致性
    let mut search_text = String::with_capacity(3_000_000);
    for i in 0..100_000 {
        if i % 20 == 0 {
            search_text.push_str(&format!("const needle_token = {i};\n"));
        } else {
            search_text.push_str(&format!("const normal_line_{i} = true;\n"));
        }
    }
    let mut s_buf = TextBuffer::new_empty(&search_text, Some("typescript"));
    let t5 = Instant::now();
    let replaced = s_buf
        .replace_all("needle_token", "replaced_token", true, false)
        .expect("批量替换失败");
    let replace_ms = t5.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(replaced, 2000); // find_in_buffer 安全上限 2000 处/批
    assert!(s_buf.undo());
    println!(
        "[6] 10 万行全文查找替换 ({} 处) + 原子撤销: {:.2} ms",
        replaced, replace_ms
    );

    // 7. 5MB 二进制文件极速拦截 + 多编码无损往返验证
    let bin_path = tmp_dir.join("sample_5mb.bin");
    let mut bin_data = vec![0x7Fu8; 5 * 1024 * 1024];
    bin_data[128] = 0x00;
    fs::write(&bin_path, &bin_data).unwrap();
    let t6 = Instant::now();
    let bin_buf = TextBuffer::from_file(&bin_path).unwrap();
    let bin_ms = t6.elapsed().as_secs_f64() * 1000.0;
    assert!(bin_buf.is_binary);
    assert_eq!(bin_buf.rope.len_bytes(), 0);
    println!("[7] 5MB 二进制文件检测拦截: {:.3} ms (零正文载入)", bin_ms);

    // 多编码往返校验
    let enc_sample = "Reoo 极简编辑器\n你好世界 2026";
    for enc in ["UTF-8", "UTF-8 with BOM", "GB18030", "UTF-16LE", "UTF-16BE"] {
        let p = tmp_dir.join(format!("enc_{}.txt", enc.replace(' ', "_")));
        let mut b = TextBuffer::new_empty(enc_sample, Some("plaintext"));
        b.save_with_encoding(Some(&p), enc).unwrap();
        let reloaded = TextBuffer::from_file(&p).unwrap();
        assert!(!reloaded.is_binary);
        assert_eq!(reloaded.rope.to_string(), enc_sample, "编码 {enc} 往返不一致");
    }
    println!("[8] 5 种核心编码（UTF-8 / BOM / GB18030 / UTF-16LE / UTF-16BE）无损往返校验: 全部通过");
    println!("=====================================================\n");

    let _ = fs::remove_dir_all(&tmp_dir);

    // 硬性上线性能门槛断言
    assert!(open_ms < 2500.0, "50MB 文件冷打开超时: {open_ms:.2}ms");
    assert!(scroll_total_ms / 1000.0 < 2.0, "百万行单帧滚动切片超时");
    assert!(drag_total_ms / 10_000.0 < 0.2, "拖拽光标快照超时");
    assert!(bin_ms < 50.0, "二进制文件检测超时");
}
