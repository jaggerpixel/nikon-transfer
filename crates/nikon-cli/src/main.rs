//! 尼康传图调试 CLI：支持 AP 探测、配对、列目录、NEF 预览提取与高速下载

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;
use std::time::Duration;

use nikon_ptpip::{
    format_guid_hex, generate_initiator_guid, parse_guid_hex, probe_ap_gateways, DownloadOptions,
    MediaKind, NikonSession, DEFAULT_PTPIP_PORT,
};

fn print_usage() {
    eprintln!(
        "用法:\n\
         nikon-cli probe\n\
         nikon-cli pair <host> [port]\n\
         nikon-cli list <host> [guid_hex]\n\
         nikon-cli preview <host> <handle_hex> <out.jpg> [guid_hex]\n\
         nikon-cli download <host> <handle_hex> <out_dir> [guid_hex]"
    );
}

fn load_or_create_guid(arg: Option<&str>) -> [u8; 16] {
    if let Some(hex) = arg {
        if let Ok(g) = parse_guid_hex(hex) {
            return g;
        }
    }
    let path = env::temp_dir().join("nikon_transfer_guid.txt");
    if let Ok(existing) = fs::read_to_string(&path) {
        if let Ok(g) = parse_guid_hex(existing.trim()) {
            return g;
        }
    }
    let g = generate_initiator_guid();
    let _ = fs::write(&path, format_guid_hex(&g));
    g
}

fn parse_handle(s: &str) -> u32 {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).unwrap_or_else(|_| {
            eprintln!("非法十六进制句柄: {s}");
            process::exit(2);
        })
    } else {
        s.parse::<u32>().unwrap_or_else(|_| {
            eprintln!("非法句柄: {s}");
            process::exit(2);
        })
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        print_usage();
        process::exit(1);
    }

    match args[1].as_str() {
        "probe" => {
            println!("正在探测尼康 AP 热点默认网关 (port {DEFAULT_PTPIP_PORT})...");
            let found = probe_ap_gateways(Duration::from_millis(800));
            if found.is_empty() {
                println!("未发现可连通的 AP 网关；若相机在局域网，请直接指定相机 IP。");
            } else {
                for ep in found {
                    println!("发现: {} -> {}:{}", ep.name, ep.host, ep.port);
                }
            }
        }
        "pair" => {
            let Some(host) = args.get(2) else {
                print_usage();
                process::exit(1);
            };
            let port = args
                .get(3)
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(DEFAULT_PTPIP_PORT);
            let guid = load_or_create_guid(None);
            let mut session = NikonSession::connect(
                host,
                port,
                guid,
                "NikonTransferMac",
                Duration::from_secs(10),
            )
            .expect("连接相机失败");
            let res = session.run_pairing().expect("配对失败");
            println!(
                "配对成功! 相机={}, PIN={:?}, InitiatorGUID={}",
                session.camera_name(),
                res.pin_hint,
                res.initiator_guid_hex
            );
        }
        "list" => {
            let Some(host) = args.get(2) else {
                print_usage();
                process::exit(1);
            };
            let guid = load_or_create_guid(args.get(3).map(String::as_str));
            let mut session = NikonSession::connect(
                host,
                DEFAULT_PTPIP_PORT,
                guid,
                "NikonTransferMac",
                Duration::from_secs(10),
            )
            .expect("连接相机失败");
            let storages = session.list_storages().expect("读取存储卡失败");
            for s in storages {
                println!(
                    "存储卷 0x{:08X}: {} (可用 {:.2} GB)",
                    s.storage_id,
                    s.description,
                    s.free_space_bytes as f64 / 1e9
                );
                let items = session.list_media(s.storage_id).expect("拉取目录失败");
                println!("  共 {} 个媒体文件:", items.len());
                for item in items.iter().take(50) {
                    let kind = match item.kind {
                        MediaKind::RawNef => "NEF",
                        MediaKind::Jpeg => "JPG",
                        MediaKind::Video => "MOV",
                        MediaKind::Heif => "HIF",
                        MediaKind::Other => "OTHER",
                    };
                    println!(
                        "    0x{:08X} [{kind}] {} ({})",
                        item.handle,
                        item.filename,
                        item.captured_at_text.as_deref().unwrap_or("-")
                    );
                }
            }
        }
        "preview" => {
            if args.len() < 5 {
                print_usage();
                process::exit(1);
            }
            let host = &args[2];
            let handle = parse_handle(&args[3]);
            let out_path = &args[4];
            let guid = load_or_create_guid(args.get(5).map(String::as_str));
            let mut session = NikonSession::connect(
                host,
                DEFAULT_PTPIP_PORT,
                guid,
                "NikonTransferMac",
                Duration::from_secs(10),
            )
            .expect("连接相机失败");
            let jpg = session
                .get_nef_embedded_preview(handle, None)
                .expect("提取 NEF 内嵌预览失败");
            fs::write(out_path, &jpg).expect("写入预览失败");
            println!("已导出内嵌 JPEG 预览: {out_path} ({} bytes)", jpg.len());
        }
        "download" => {
            if args.len() < 5 {
                print_usage();
                process::exit(1);
            }
            let host = &args[2];
            let handle = parse_handle(&args[3]);
            let out_dir = PathBuf::from(&args[4]);
            let guid = load_or_create_guid(args.get(5).map(String::as_str));
            let mut session = NikonSession::connect(
                host,
                DEFAULT_PTPIP_PORT,
                guid,
                "NikonTransferMac",
                Duration::from_secs(10),
            )
            .expect("连接相机失败");
            let info = session
                .get_object_info(0, handle)
                .expect("获取文件信息失败");
            let dest = out_dir.join(&info.filename);
            let opts = DownloadOptions::default();
            let written = session
                .download_to_file(
                    handle,
                    &info.filename,
                    &dest,
                    Some(info.size_bytes),
                    &opts,
                    None,
                    |p| {
                        let pct = if p.total_bytes > 0 {
                            (p.bytes_done as f64 / p.total_bytes as f64) * 100.0
                        } else {
                            0.0
                        };
                        eprint!("\r下载 {}: {pct:.1}%", p.filename);
                    },
                )
                .expect("下载失败");
            eprintln!("\n完成: {} ({written} bytes)", dest.display());
        }
        _ => {
            print_usage();
            process::exit(1);
        }
    }
}
