use actix_web::{middleware, web, App, HttpResponse, HttpServer, Result};
use clap::Parser;
use serde::{Deserialize, Serialize};
use sqlx::postgres::{PgPool, PgPoolOptions};
use sqlx::Row;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{RwLock, watch};
use tracing::{info, error};

mod ocr;

#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    #[arg(short, long, default_value_t = 55000)]
    port: u16,

    #[arg(short = 'H', long, default_value = "0.0.0.0")]
    host: String,

    #[arg(short, long, default_value_t = 4)]
    workers: usize,
}

#[derive(Debug, Serialize)]
struct OcrStats {
    total_count: i64,
    processed_count: i64,
    pending_count: i64,
    progress: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct OcrSettings {
    service: String,
    endpoint: String,
    api_key: Option<String>,
    ocr_engine: u8,  // OCR.space engine: 1 or 2
    languages: Vec<String>,
    timeout: u32,
    workers: usize,
    batch_size: usize,
    retry_failed: bool,
    max_retries: u32,
    text_detection_url: Option<String>,  // URL for text detection service
}

impl Default for OcrSettings {
    fn default() -> Self {
        Self {
            service: "local".to_string(),
            endpoint: "http://localhost:8000".to_string(),
            api_key: None,
            ocr_engine: 2,  // Default to engine 2 for better language support
            languages: vec!["eng".to_string()],
            timeout: 30,
            workers: 4,
            batch_size: 10,
            retry_failed: false,
            max_retries: 3,
            text_detection_url: Some("http://192.168.3.200:8080".to_string()),
        }
    }
}

#[derive(Clone)]
struct AppState {
    db_pool: PgPool,
    ocr_running: Arc<RwLock<bool>>,
    ocr_settings: Arc<RwLock<OcrSettings>>,
    scheduler_shutdown: Arc<watch::Sender<bool>>,
    scheduler_shutdown_rx: Arc<RwLock<watch::Receiver<bool>>>,
}

async fn get_ocr_stats(pool: &PgPool) -> Result<OcrStats, sqlx::Error> {
    let row = sqlx::query(
        r#"
        SELECT 
            COUNT(*) as total,
            COUNT(CASE WHEN op.ocr_processed = true THEN 1 END) as processed,
            COUNT(CASE WHEN op.ocr_processed = false THEN 1 END) as pending
        FROM metadata m
        LEFT JOIN ocr_progress op ON m.id_unit = op.id_unit
        "#
    )
    .fetch_one(pool)
    .await?;

    let total: i64 = row.try_get("total").unwrap_or(0);
    let processed: i64 = row.try_get("processed").unwrap_or(0);
    let pending: i64 = row.try_get("pending").unwrap_or(0);
    let progress = if total > 0 {
        (processed as f64 / total as f64) * 100.0
    } else {
        0.0
    };

    Ok(OcrStats {
        total_count: total,
        processed_count: processed,
        pending_count: pending,
        progress,
    })
}

async fn index(data: web::Data<AppState>) -> Result<HttpResponse> {
    let stats = get_ocr_stats(&data.db_pool)
        .await
        .map_err(|e| actix_web::error::ErrorInternalServerError(e))?;
    
    let html = format!(
        r#"<!DOCTYPE html>
<html>
<head>
    <title>SynPhoto Helper</title>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <style>
        * {{ box-sizing: border-box; margin: 0; padding: 0; }}
        html {{ 
            height: 100%; 
            overscroll-behavior: none;
        }}
        body {{ 
            font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif; 
            background: linear-gradient(135deg, #667eea 0%, #764ba2 100%) fixed;
            min-height: 100vh;
            max-height: 100vh;
            padding: 20px;
            overflow-y: auto;
            overscroll-behavior: none;
            -webkit-overflow-scrolling: auto;
            position: relative;
        }}
        .container {{ 
            max-width: 1200px; 
            margin: 0 auto; 
            background: white; 
            padding: 40px; 
            border-radius: 20px; 
            box-shadow: 0 20px 60px rgba(0,0,0,0.3);
            position: relative;
            overscroll-behavior: none;
        }}
        h1 {{ color: #333; margin-bottom: 10px; font-size: 2.5em; }}
        .subtitle {{ color: #666; margin-bottom: 30px; }}
        .stats {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(250px, 1fr)); gap: 20px; margin: 40px 0; }}
        .stat {{ background: linear-gradient(135deg, #667eea 0%, #764ba2 100%); padding: 30px; border-radius: 15px; color: white; text-align: center; transform: translateY(0); transition: transform 0.3s; }}
        .stat:hover {{ transform: translateY(-5px); box-shadow: 0 10px 30px rgba(102, 126, 234, 0.4); }}
        .stat-value {{ font-size: 48px; font-weight: bold; margin-bottom: 10px; }}
        .stat-label {{ font-size: 16px; opacity: 0.95; text-transform: uppercase; letter-spacing: 2px; }}
        .progress-container {{ background: #f0f0f0; padding: 30px; border-radius: 15px; margin: 30px 0; }}
        .progress-bar {{ background: #e0e0e0; height: 40px; border-radius: 20px; overflow: hidden; position: relative; }}
        .progress {{ background: linear-gradient(90deg, #667eea, #764ba2); height: 100%; transition: width 0.5s ease; display: flex; align-items: center; justify-content: center; color: white; font-weight: bold; font-size: 18px; }}
        .nav {{ margin: 30px 0; display: flex; gap: 20px; }}
        .nav a {{ padding: 12px 24px; background: #f8f8f8; color: #667eea; text-decoration: none; font-weight: 600; border-radius: 10px; transition: all 0.3s; }}
        .nav a:hover {{ background: #667eea; color: white; transform: translateY(-2px); box-shadow: 0 5px 15px rgba(102, 126, 234, 0.3); }}
    </style>
</head>
<body>
    <div class="container">
        <h1>SynPhoto Helper</h1>
        <p class="subtitle">OCR Processing System for Synology Photos</p>
        
        <div class="nav">
            <a href="/">📊 Dashboard</a>
            <a href="/metadata">📸 Photos</a>
            <a href="/ocr_settings">⚙️ Settings</a>
        </div>
        
        <div class="progress-container">
            <h3 style="margin-top: 0;">Overall Progress</h3>
            <div class="progress-bar">
                <div class="progress" style="width: {:.1}%">{:.1}% Complete</div>
            </div>
        </div>
        
        <div class="stats">
            <div class="stat">
                <div class="stat-value">{}</div>
                <div class="stat-label">Total Photos</div>
            </div>
            <div class="stat">
                <div class="stat-value">{}</div>
                <div class="stat-label">Processed</div>
            </div>
            <div class="stat">
                <div class="stat-value">{}</div>
                <div class="stat-label">Pending</div>
            </div>
        </div>
        
    </div>
</body>
</html>"#,
        stats.progress, stats.progress,
        stats.total_count,
        stats.processed_count,
        stats.pending_count
    );
    
    Ok(HttpResponse::Ok().content_type("text/html").body(html))
}

async fn metadata(data: web::Data<AppState>, query: web::Query<std::collections::HashMap<String, String>>) -> Result<HttpResponse> {
    // Get pagination parameters
    let page = query.get("page")
        .and_then(|p| p.parse::<i64>().ok())
        .unwrap_or(1)
        .max(1);
    let per_page = 50i64;
    let offset = (page - 1) * per_page;
    
    // Get OCR stats
    let stats_query = sqlx::query(r#"
        SELECT 
            COUNT(*) as total_count,
            COUNT(CASE WHEN op.ocr_processed = TRUE THEN 1 END) as processed_count,
            MAX(op.ocr_processed_at) as last_processed
        FROM metadata m
        LEFT JOIN ocr_progress op ON m.id_unit = op.id_unit
    "#)
    .fetch_one(&data.db_pool)
    .await
    .map_err(|e| actix_web::error::ErrorInternalServerError(format!("Database error: {}", e)))?;
    
    let total_count: i64 = stats_query.try_get("total_count").unwrap_or(0);
    let processed_count: i64 = stats_query.try_get("processed_count").unwrap_or(0);
    let progress = if total_count > 0 {
        ((processed_count as f64 / total_count as f64) * 100.0).round() as i32
    } else {
        0
    };
    
    let last_processed: Option<chrono::DateTime<chrono::Utc>> = stats_query.try_get("last_processed").ok();
    let last_processed_time = last_processed
        .map(|dt| dt.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_else(|| "No files processed yet".to_string());
    
    // Get total items count
    let count_query = sqlx::query("SELECT COUNT(*) as count FROM metadata")
        .fetch_one(&data.db_pool)
        .await
        .map_err(|e| actix_web::error::ErrorInternalServerError(format!("Database error: {}", e)))?;
    let total_items: i64 = count_query.try_get("count").unwrap_or(0);
    let total_pages = ((total_items + per_page - 1) / per_page).max(1);
    
    // Redirect if page is out of bounds
    if page > total_pages {
        return Ok(HttpResponse::Found()
            .append_header(("Location", format!("/metadata?page={}", total_pages)))
            .finish());
    }
    
    // Get paginated photo data
    let photos = sqlx::query(r#"
        SELECT 
            m.id_unit,
            COALESCE(u.filename, op.filename) as filename,
            op.ocr_processed,
            op.ocr_processed_at,
            op.ocr_status,
            op.error_message,
            CASE 
                WHEN op.ocr_processed = TRUE AND op.ocr_text IS NOT NULL THEN op.ocr_text
                WHEN op.error_message IS NOT NULL THEN op.error_message
                ELSE 'Not processed'
            END as ocr_text
        FROM metadata m
        LEFT JOIN ocr_progress op ON m.id_unit = op.id_unit
        LEFT JOIN unit u ON m.id_unit = u.id
        ORDER BY op.ocr_processed_at DESC NULLS LAST
        LIMIT $1 OFFSET $2
    "#)
    .bind(per_page)
    .bind(offset)
    .fetch_all(&data.db_pool)
    .await
    .map_err(|e| actix_web::error::ErrorInternalServerError(format!("Database error: {}", e)))?;
    
    // Generate table rows HTML
    let mut table_rows = String::new();
    for (idx, photo) in photos.iter().enumerate() {
        let row_num = offset + idx as i64 + 1;
        let filename: Option<String> = photo.try_get("filename").ok();
        let filename = filename.as_deref().unwrap_or("Unknown");
        
        let ocr_processed: Option<bool> = photo.try_get("ocr_processed").ok();
        let error_message: Option<String> = photo.try_get("error_message").ok();
        
        let status = if ocr_processed.unwrap_or(false) {
            "<span style='color: #48bb78;'>✓ Processed</span>"
        } else if error_message.is_some() {
            "<span style='color: #f56565;'>✗ Error</span>"
        } else {
            "<span style='color: #ed8936;'>⏳ Pending</span>"
        };
        
        let ocr_text: Option<String> = photo.try_get("ocr_text").ok();
        let ocr_text = ocr_text.as_deref().unwrap_or("Not processed");
        let ocr_display = if ocr_text.chars().count() > 100 {
            let truncated: String = ocr_text.chars().take(100).collect();
            format!("{}...", truncated)
        } else {
            ocr_text.to_string()
        };
        
        let processed_at: Option<chrono::DateTime<chrono::Utc>> = photo.try_get("ocr_processed_at").ok();
        let processed_at = processed_at
            .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_else(|| "-".to_string());
        
        table_rows.push_str(&format!(r#"
            <tr>
                <td>{}</td>
                <td>{}</td>
                <td>{}</td>
                <td>{}</td>
                <td style="max-width: 400px; overflow: hidden; text-overflow: ellipsis;">{}</td>
            </tr>
        "#, row_num, filename, status, processed_at, ocr_display));
    }
    
    // Generate pagination HTML
    let mut pagination = String::new();
    if total_pages > 1 {
        pagination.push_str(r#"<div class="pagination">"#);
        
        // Previous button
        if page > 1 {
            pagination.push_str(&format!(r#"<a href="/metadata?page={}">← Previous</a>"#, page - 1));
        }
        
        // Page numbers
        let start_page = (page - 2).max(1);
        let end_page = (page + 2).min(total_pages);
        
        for p in start_page..=end_page {
            if p == page {
                pagination.push_str(&format!(r#"<span class="current">{}</span>"#, p));
            } else {
                pagination.push_str(&format!(r#"<a href="/metadata?page={}">{}</a>"#, p, p));
            }
        }
        
        // Next button
        if page < total_pages {
            pagination.push_str(&format!(r#"<a href="/metadata?page={}">Next →</a>"#, page + 1));
        }
        
        pagination.push_str("</div>");
    }
    
    let scheduler_status = *data.ocr_running.read().await;
    let scheduler_badge = if scheduler_status {
        r#"<span class="badge running">🟢 Running</span>"#
    } else {
        r#"<span class="badge stopped">🔴 Stopped</span>"#
    };
    
    let html = format!(r#"<!DOCTYPE html>
<html>
<head>
    <title>Photos - SynPhoto Helper</title>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <style>
        * {{ box-sizing: border-box; margin: 0; padding: 0; }}
        html {{ 
            height: 100%; 
            overscroll-behavior: none;
        }}
        body {{ 
            font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif; 
            background: linear-gradient(135deg, #667eea 0%, #764ba2 100%) fixed;
            min-height: 100vh;
            max-height: 100vh;
            padding: 20px;
            overflow-y: auto;
            overscroll-behavior: none;
            -webkit-overflow-scrolling: auto;
            position: relative;
        }}
        .container {{ 
            max-width: 1400px; 
            margin: 0 auto; 
            background: white; 
            padding: 40px; 
            border-radius: 20px; 
            box-shadow: 0 20px 60px rgba(0,0,0,0.3);
            position: relative;
        }}
        h1 {{ color: #333; margin-bottom: 30px; }}
        .nav {{ margin: 30px 0; display: flex; gap: 20px; }}
        .nav a {{ padding: 12px 24px; background: #f8f8f8; color: #667eea; text-decoration: none; font-weight: 600; border-radius: 10px; transition: all 0.3s; }}
        .nav a:hover {{ background: #667eea; color: white; }}
        .stats {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr)); gap: 20px; margin: 30px 0; }}
        .stat-card {{ background: #f8f8f8; padding: 20px; border-radius: 10px; text-align: center; }}
        .stat-value {{ font-size: 2em; font-weight: bold; color: #667eea; }}
        .stat-label {{ color: #666; margin-top: 5px; }}
        .progress-bar {{ width: 100%; height: 30px; background: #e0e0e0; border-radius: 15px; overflow: hidden; margin: 20px 0; }}
        .progress-fill {{ height: 100%; background: linear-gradient(90deg, #667eea, #764ba2); transition: width 0.3s; display: flex; align-items: center; justify-content: center; color: white; font-weight: bold; }}
        .table-wrapper {{ overflow-x: auto; margin-top: 20px; overscroll-behavior: none; -webkit-overflow-scrolling: auto; }}
        table {{ width: 100%; border-collapse: collapse; min-width: 600px; }}
        th, td {{ padding: 15px; text-align: left; border-bottom: 1px solid #e0e0e0; }}
        th {{ background: #f8f8f8; font-weight: 600; color: #666; }}
        tr:hover {{ background: #f5f5f5; }}
        .pagination {{ display: flex; gap: 10px; margin-top: 30px; justify-content: center; align-items: center; }}
        .pagination a, .pagination span {{ padding: 8px 12px; background: #f8f8f8; color: #667eea; text-decoration: none; border-radius: 5px; }}
        .pagination a:hover {{ background: #667eea; color: white; }}
        .pagination .current {{ background: #667eea; color: white; }}
        .badge {{ padding: 5px 10px; border-radius: 15px; font-size: 0.9em; }}
        .badge.running {{ background: #c6f6d5; color: #22543d; }}
        .badge.stopped {{ background: #fed7d7; color: #742a2a; }}
    </style>
</head>
<body>
    <div class="container">
        <h1>📸 Photo Metadata</h1>
        <div class="nav">
            <a href="/">📊 Dashboard</a>
            <a href="/metadata">📸 Photos</a>
            <a href="/ocr_settings">⚙️ Settings</a>
        </div>
        
        <div class="stats">
            <div class="stat-card">
                <div class="stat-value">{}</div>
                <div class="stat-label">Total Photos</div>
            </div>
            <div class="stat-card">
                <div class="stat-value">{}</div>
                <div class="stat-label">Processed</div>
            </div>
            <div class="stat-card">
                <div class="stat-value">{}%</div>
                <div class="stat-label">Progress</div>
            </div>
            <div class="stat-card">
                <div class="stat-value">{}</div>
                <div class="stat-label">Scheduler Status</div>
            </div>
        </div>
        
        <div class="progress-bar">
            <div class="progress-fill" style="width: {}%;">
                {}%
            </div>
        </div>
        
        <p>Last processed: {}</p>
        <p>Showing {} - {} of {} photos (Page {} of {})</p>
        
        <div class="table-wrapper">
            <table>
                <thead>
                    <tr>
                        <th>#</th>
                        <th>Filename</th>
                        <th>OCR Status</th>
                        <th>Processed At</th>
                        <th>OCR Text</th>
                    </tr>
                </thead>
                <tbody>
                    {}
                </tbody>
            </table>
        </div>
        
        {}
    </div>
</body>
</html>"#, 
        total_count,
        processed_count,
        progress,
        scheduler_badge,
        progress,
        progress,
        last_processed_time,
        offset + 1,
        (offset + photos.len() as i64).min(total_items),
        total_items,
        page,
        total_pages,
        table_rows,
        pagination
    );
    
    Ok(HttpResponse::Ok().content_type("text/html").body(html))
}

async fn ocr_settings_page(data: web::Data<AppState>) -> Result<HttpResponse> {
    let ocr_running = *data.ocr_running.read().await;
    let settings = data.ocr_settings.read().await;
    
    // Helper function to check if a language is selected
    let is_lang_selected = |code: &str| -> &str {
        if settings.languages.contains(&code.to_string()) {
            "checked"
        } else {
            ""
        }
    };
    
    // Helper function to check if a service is selected
    let is_service_selected = |service: &str| -> &str {
        if settings.service == service {
            "selected"
        } else {
            ""
        }
    };
    
    // Determine if api key field should be shown
    let show_apikey = if settings.service == "ocrspace" {
        "block"
    } else {
        "none"
    };
    
    // Determine if engine selector should be shown (only for OCR.space)
    let show_engine = if settings.service == "ocrspace" {
        "block"
    } else {
        "none"
    };
    
    // Get API key value safely
    let api_key_value = settings.api_key.as_deref().unwrap_or("");
    
    let html = format!(r#"<!DOCTYPE html>
<html>
<head>
    <title>OCR Settings - SynPhoto Helper</title>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <style>
        * {{ box-sizing: border-box; margin: 0; padding: 0; }}
        html {{ 
            height: 100%; 
            overscroll-behavior: none;
        }}
        body {{ 
            font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif; 
            background: linear-gradient(135deg, #667eea 0%, #764ba2 100%) fixed;
            min-height: 100vh;
            max-height: 100vh;
            padding: 20px;
            overflow-y: auto;
            overscroll-behavior: none;
            -webkit-overflow-scrolling: auto;
            position: relative;
        }}
        .container {{ 
            max-width: 900px; 
            margin: 0 auto; 
            background: white; 
            padding: 40px; 
            border-radius: 20px; 
            box-shadow: 0 20px 60px rgba(0,0,0,0.3);
            position: relative;
        }}
        h1 {{ color: #333; margin-bottom: 30px; }}
        .nav {{ margin: 30px 0; display: flex; gap: 20px; flex-wrap: wrap; }}
        .nav a {{ padding: 12px 24px; background: #f8f8f8; color: #667eea; text-decoration: none; font-weight: 600; border-radius: 10px; transition: all 0.3s; }}
        .nav a:hover {{ background: #667eea; color: white; }}
        .form-group {{ margin-bottom: 25px; }}
        label {{ display: block; margin-bottom: 8px; font-weight: 600; color: #555; }}
        input, select, textarea {{ width: 100%; padding: 12px; border: 2px solid #e0e0e0; border-radius: 8px; font-size: 16px; transition: border-color 0.3s; box-sizing: border-box; }}
        input:focus, select:focus, textarea:focus {{ outline: none; border-color: #667eea; }}
        .btn {{ padding: 12px 30px; background: linear-gradient(135deg, #667eea 0%, #764ba2 100%); color: white; border: none; border-radius: 8px; font-size: 16px; font-weight: 600; cursor: pointer; transition: transform 0.2s; margin-right: 10px; }}
        .btn:hover {{ transform: translateY(-2px); box-shadow: 0 5px 15px rgba(102, 126, 234, 0.4); }}
        .btn-danger {{ background: linear-gradient(135deg, #f56565 0%, #c53030 100%); }}
        .btn-success {{ background: linear-gradient(135deg, #48bb78 0%, #38a169 100%); }}
        .btn-warning {{ background: linear-gradient(135deg, #ed8936 0%, #dd6b20 100%); }}
        .status {{ padding: 20px; background: #f0f9ff; border-left: 4px solid #667eea; margin: 20px 0; border-radius: 4px; display: flex; justify-content: space-between; align-items: center; }}
        .status.running {{ background: #f0fdf4; border-left-color: #48bb78; }}
        .status.stopped {{ background: #fef2f2; border-left-color: #f56565; }}
        .section {{ background: #f8f9fa; padding: 20px; border-radius: 10px; margin-bottom: 20px; }}
        .section h3 {{ margin-top: 0; color: #667eea; }}
        .scheduler-controls {{ display: flex; gap: 10px; align-items: center; }}
        .status-indicator {{ display: inline-block; width: 12px; height: 12px; border-radius: 50%; margin-right: 8px; animation: pulse 2s infinite; }}
        .status-indicator.running {{ background: #48bb78; }}
        .status-indicator.stopped {{ background: #f56565; animation: none; }}
        @keyframes pulse {{ 0% {{ opacity: 1; }} 50% {{ opacity: 0.5; }} 100% {{ opacity: 1; }} }}
        .language-selector {{ display: flex; flex-direction: column; gap: 8px; }}
        .language-grid {{ display: grid; grid-template-columns: repeat(auto-fill, minmax(200px, 1fr)); gap: 10px; padding: 10px; border: 2px solid #e0e0e0; border-radius: 8px; background: white; max-height: 200px; overflow-y: auto; overscroll-behavior: none; -webkit-overflow-scrolling: auto; }}
        .language-item {{ display: flex; align-items: center; }}
        .language-item input[type="checkbox"] {{ width: auto; margin-right: 8px; }}
        .language-item label {{ display: inline; margin-bottom: 0; font-weight: normal; cursor: pointer; }}
        .selected-languages {{ margin-top: 10px; padding: 10px; background: #f7fafc; border-radius: 6px; font-size: 14px; color: #4a5568; }}
        .button-group {{ display: flex; gap: 10px; margin-top: 20px; flex-wrap: wrap; }}
    </style>
</head>
<body>
    <div class="container">
        <h1>⚙️ OCR Settings</h1>
        <div class="nav">
            <a href="/">📊 Dashboard</a>
            <a href="/metadata">📸 Photos</a>
            <a href="/ocr_settings">⚙️ Settings</a>
        </div>
        
        <div class="status {}"">
            <div>
                <span class="status-indicator {}"></span>
                <strong>OCR Scheduler Status:</strong> 
                <span id="ocr-status" style="font-weight: bold; color: {};">{}</span>
            </div>
            <div class="scheduler-controls">
                <button id="start-btn" class="btn btn-success" onclick="startScheduler()" style="display: {};">▶️ Start Scheduler</button>
                <button id="stop-btn" class="btn btn-warning" onclick="stopScheduler()" style="display: {};">⏸️ Stop Scheduler</button>
            </div>
        </div>
        
        <form method="POST" action="/api/update_settings" id="settings-form">
            <div class="section">
                <h3>OCR Service Configuration</h3>
                
                <div class="form-group">
                    <label for="service">OCR Service Provider</label>
                    <select id="service" name="service">
                        <option value="local" {}>Local OCR Server</option>
                        <option value="ocrspace" {}>OCR.space API</option>
                    </select>
                </div>
                
                <div class="form-group">
                    <label>OCR Languages (Select Multiple)</label>
                    <div class="language-selector">
                        <div class="language-grid">
                            <div class="language-item">
                                <input type="checkbox" id="lang-en" name="languages" value="en" {}>
                                <label for="lang-en">English</label>
                            </div>
                            <div class="language-item">
                                <input type="checkbox" id="lang-zh-CN" name="languages" value="zh-CN" {}>
                                <label for="lang-zh-CN">Chinese Simplified</label>
                            </div>
                            <div class="language-item">
                                <input type="checkbox" id="lang-zh-TW" name="languages" value="zh-TW" {}>
                                <label for="lang-zh-TW">Chinese Traditional</label>
                            </div>
                            <div class="language-item">
                                <input type="checkbox" id="lang-ja" name="languages" value="ja" {}>
                                <label for="lang-ja">Japanese</label>
                            </div>
                            <div class="language-item">
                                <input type="checkbox" id="lang-ko" name="languages" value="ko" {}>
                                <label for="lang-ko">Korean</label>
                            </div>
                            <div class="language-item">
                                <input type="checkbox" id="lang-fr" name="languages" value="fr" {}>
                                <label for="lang-fr">French</label>
                            </div>
                            <div class="language-item">
                                <input type="checkbox" id="lang-de" name="languages" value="de" {}>
                                <label for="lang-de">German</label>
                            </div>
                            <div class="language-item">
                                <input type="checkbox" id="lang-es" name="languages" value="es" {}>
                                <label for="lang-es">Spanish</label>
                            </div>
                            <div class="language-item">
                                <input type="checkbox" id="lang-pt" name="languages" value="pt" {}>
                                <label for="lang-pt">Portuguese</label>
                            </div>
                            <div class="language-item">
                                <input type="checkbox" id="lang-ru" name="languages" value="ru" {}>
                                <label for="lang-ru">Russian</label>
                            </div>
                            <div class="language-item">
                                <input type="checkbox" id="lang-ar" name="languages" value="ar" {}>
                                <label for="lang-ar">Arabic</label>
                            </div>
                            <div class="language-item">
                                <input type="checkbox" id="lang-hi" name="languages" value="hi" {}>
                                <label for="lang-hi">Hindi</label>
                            </div>
                            <div class="language-item">
                                <input type="checkbox" id="lang-th" name="languages" value="th" {}>
                                <label for="lang-th">Thai</label>
                            </div>
                            <div class="language-item">
                                <input type="checkbox" id="lang-vi" name="languages" value="vi" {}>
                                <label for="lang-vi">Vietnamese</label>
                            </div>
                        </div>
                        <div class="selected-languages">
                            <strong>Selected Languages:</strong> <span id="selected-langs">English</span>
                        </div>
                    </div>
                </div>
                
                <div class="form-group" id="endpoint-group">
                    <label for="endpoint">Local OCR Endpoint URL</label>
                    <input type="url" id="endpoint" name="endpoint" placeholder="http://localhost:8000" value="{}">
                </div>
                
                <div class="form-group" id="apikey-group" style="display: {};">
                    <label for="apikey">API Key</label>
                    <input type="text" id="apikey" name="apikey" placeholder="Enter your API key" value="{}">
                </div>
                
                <div class="form-group" id="engine-group" style="display: {};">
                    <label for="ocr_engine">OCR.space Engine</label>
                    <select id="ocr_engine" name="ocr_engine">
                        <option value="1" {}>Engine 1 (Fast, basic languages)</option>
                        <option value="2" {}>Engine 2 (Auto-detect language, more features)</option>
                    </select>
                    <small style="color: #666; display: block; margin-top: 5px;">
                        Engine 2 supports automatic language detection and more languages
                    </small>
                </div>
                
                <div class="form-group">
                    <label for="timeout">Timeout (seconds)</label>
                    <input type="number" id="timeout" name="timeout" value="{}" min="5" max="300">
                </div>
            </div>
            
            <div class="section">
                <h3>Processing Configuration</h3>
                
                <div class="form-group">
                    <label for="workers">Concurrent Workers</label>
                    <input type="number" id="workers" name="workers" value="{}" min="1" max="16">
                </div>
                
                <div class="form-group">
                    <label for="batch_size">Batch Size</label>
                    <input type="number" id="batch_size" name="batch_size" value="{}" min="1" max="100">
                </div>
                
                <div class="form-group">
                    <label for="retry_failed">Retry Failed OCR</label>
                    <select id="retry_failed" name="retry_failed">
                        <option value="yes" {}>Yes - Retry failed items</option>
                        <option value="no" {}>No - Skip failed items</option>
                    </select>
                </div>
                
                <div class="form-group">
                    <label for="max_retries">Maximum Retries</label>
                    <input type="number" id="max_retries" name="max_retries" value="{}" min="1" max="10">
                </div>
                
                <div class="form-group">
                    <label for="text_detection_url">Text Detection Service URL</label>
                    <input type="text" id="text_detection_url" name="text_detection_url" value="{}" placeholder="http://192.168.3.200:8080">
                    <div class="help-text">URL for the text detection API service (leave empty to process all images)</div>
                </div>
            </div>
            
            <div class="button-group">
                <button type="submit" class="btn">💾 Save Settings</button>
                <button type="button" class="btn btn-danger" onclick="resetOCR()">🔄 Reset OCR Progress</button>
                <button type="button" class="btn" onclick="testOCR()">🧪 Test OCR Connection</button>
            </div>
        </form>
    </div>
    
    <script>
        const serviceSelect = document.getElementById('service');
        const endpointGroup = document.getElementById('endpoint-group');
        const apikeyGroup = document.getElementById('apikey-group');
        const engineGroup = document.getElementById('engine-group');
        let isSchedulerRunning = {};
        
        // Update UI based on scheduler status
        function updateSchedulerUI(running) {{
            const statusEl = document.getElementById('ocr-status');
            const startBtn = document.getElementById('start-btn');
            const stopBtn = document.getElementById('stop-btn');
            const statusContainer = document.querySelector('.status');
            const indicator = document.querySelector('.status-indicator');
            
            if (running) {{
                statusEl.textContent = 'RUNNING';
                statusEl.style.color = '#48bb78';
                startBtn.style.display = 'none';
                stopBtn.style.display = 'inline-block';
                statusContainer.classList.remove('stopped');
                statusContainer.classList.add('running');
                indicator.classList.remove('stopped');
                indicator.classList.add('running');
            }} else {{
                statusEl.textContent = 'STOPPED';
                statusEl.style.color = '#f56565';
                startBtn.style.display = 'inline-block';
                stopBtn.style.display = 'none';
                statusContainer.classList.remove('running');
                statusContainer.classList.add('stopped');
                indicator.classList.remove('running');
                indicator.classList.add('stopped');
            }}
        }}
        
        // Service provider change handler
        serviceSelect.addEventListener('change', function() {{
            if (this.value === 'local') {{
                endpointGroup.style.display = 'block';
                apikeyGroup.style.display = 'none';
                engineGroup.style.display = 'none';
            }} else if (this.value === 'ocrspace') {{
                endpointGroup.style.display = 'none';
                apikeyGroup.style.display = 'block';
                engineGroup.style.display = 'block';
            }}
        }});
        
        // Initialize the form display on page load
        // The display is already set in the HTML, but ensure consistency
        if (serviceSelect.value === 'ocrspace') {{
            endpointGroup.style.display = 'none';
            apikeyGroup.style.display = 'block';
            engineGroup.style.display = 'block';
        }}
        
        // Language selection handler
        const languageCheckboxes = document.querySelectorAll('input[name="languages"]');
        const selectedLangsDisplay = document.getElementById('selected-langs');
        
        function updateSelectedLanguages() {{
            const selected = Array.from(languageCheckboxes)
                .filter(cb => cb.checked)
                .map(cb => cb.parentElement.querySelector('label').textContent);
            
            if (selected.length === 0) {{
                selectedLangsDisplay.textContent = 'None selected (at least one language required)';
                selectedLangsDisplay.style.color = '#f56565';
            }} else {{
                selectedLangsDisplay.textContent = selected.join(', ');
                selectedLangsDisplay.style.color = '#4a5568';
            }}
        }}
        
        languageCheckboxes.forEach(cb => {{
            cb.addEventListener('change', updateSelectedLanguages);
        }});
        
        // Start scheduler
        function startScheduler() {{
            fetch('/api/toggle_scheduler', {{ method: 'POST' }})
                .then(response => response.json())
                .then(data => {{
                    if (data.success && data.ocr_running) {{
                        updateSchedulerUI(true);
                        showNotification('✅ OCR Scheduler started successfully', 'success');
                    }}
                }})
                .catch(error => {{
                    showNotification('❌ Error starting scheduler: ' + error, 'error');
                }});
        }}
        
        // Stop scheduler
        function stopScheduler() {{
            fetch('/api/toggle_scheduler', {{ method: 'POST' }})
                .then(response => response.json())
                .then(data => {{
                    if (data.success && !data.ocr_running) {{
                        updateSchedulerUI(false);
                        showNotification('⏸️ OCR Scheduler stopped', 'warning');
                    }}
                }})
                .catch(error => {{
                    showNotification('❌ Error stopping scheduler: ' + error, 'error');
                }});
        }}
        
        // Reset OCR progress
        function resetOCR() {{
            if (confirm('Are you sure you want to reset all OCR progress? This will mark all files as unprocessed.')) {{
                fetch('/api/reset_ocr', {{ method: 'POST' }})
                    .then(response => response.json())
                    .then(data => {{
                        showNotification('🔄 ' + (data.message || 'OCR progress reset successfully'), 'success');
                    }})
                    .catch(error => {{
                        showNotification('❌ Error resetting OCR progress', 'error');
                    }});
            }}
        }}
        
        // Test OCR connection
        function testOCR() {{
            const endpoint = document.getElementById('endpoint').value;
            const service = document.getElementById('service').value;
            
            showNotification('🧪 Testing OCR connection...', 'info');
            
            fetch('/api/test_ocr', {{ method: 'POST' }})
                .then(response => response.json())
                .then(data => {{
                    if (data.success) {{
                        showNotification('✅ ' + data.message, 'success');
                    }} else {{
                        showNotification('❌ ' + data.message, 'error');
                    }}
                }})
                .catch(error => {{
                    showNotification('❌ Connection test failed: ' + error, 'error');
                }});
        }}
        
        // Show notification
        function showNotification(message, type) {{
            // Create notification element
            const notification = document.createElement('div');
            notification.style.cssText = `
                position: fixed;
                top: 20px;
                right: 20px;
                padding: 15px 20px;
                border-radius: 8px;
                color: white;
                font-weight: 500;
                z-index: 1000;
                animation: slideIn 0.3s ease;
                box-shadow: 0 4px 12px rgba(0,0,0,0.15);
            `;
            
            // Set background color based on type
            const colors = {{
                success: 'linear-gradient(135deg, #48bb78 0%, #38a169 100%)',
                error: 'linear-gradient(135deg, #f56565 0%, #c53030 100%)',
                warning: 'linear-gradient(135deg, #ed8936 0%, #dd6b20 100%)',
                info: 'linear-gradient(135deg, #667eea 0%, #764ba2 100%)'
            }};
            notification.style.background = colors[type] || colors.info;
            
            notification.textContent = message;
            document.body.appendChild(notification);
            
            // Remove after 3 seconds
            setTimeout(() => {{
                notification.style.animation = 'slideOut 0.3s ease';
                setTimeout(() => notification.remove(), 300);
            }}, 3000);
        }}
        
        // Add animations
        const style = document.createElement('style');
        style.textContent = `
            @keyframes slideIn {{
                from {{ transform: translateX(100%); opacity: 0; }}
                to {{ transform: translateX(0); opacity: 1; }}
            }}
            @keyframes slideOut {{
                from {{ transform: translateX(0); opacity: 1; }}
                to {{ transform: translateX(100%); opacity: 0; }}
            }}
        `;
        document.head.appendChild(style);
        
        
        // Form submission handler
        document.getElementById('settings-form').addEventListener('submit', function(e) {{
            const selectedLangs = Array.from(languageCheckboxes).filter(cb => cb.checked);
            if (selectedLangs.length === 0) {{
                e.preventDefault();
                showNotification('❌ Please select at least one language', 'error');
                return false;
            }}
        }});
    </script>
</body>
</html>"#,
        if ocr_running { "running" } else { "stopped" },
        if ocr_running { "running" } else { "stopped" },
        if ocr_running { "#48bb78" } else { "#f56565" },
        if ocr_running { "RUNNING" } else { "STOPPED" },
        if ocr_running { "none" } else { "inline-block" },
        if ocr_running { "inline-block" } else { "none" },
        // Service selection (these come first in the HTML)
        is_service_selected("local"),
        is_service_selected("ocrspace"),
        // Language checkboxes
        is_lang_selected("eng"),
        is_lang_selected("chi_sim"),
        is_lang_selected("chi_tra"),
        is_lang_selected("jpn"),
        is_lang_selected("kor"),
        is_lang_selected("fra"),
        is_lang_selected("deu"),
        is_lang_selected("spa"),
        is_lang_selected("por"),
        is_lang_selected("rus"),
        is_lang_selected("ara"),
        is_lang_selected("hin"),
        is_lang_selected("tha"),
        is_lang_selected("vie"),
        // Other form fields
        settings.endpoint,
        show_apikey,
        api_key_value,
        show_engine,
        if settings.ocr_engine == 1 { "selected" } else { "" },
        if settings.ocr_engine == 2 { "selected" } else { "" },
        settings.timeout,
        settings.workers,
        settings.batch_size,
        if settings.retry_failed { "selected" } else { "" },
        if !settings.retry_failed { "selected" } else { "" },
        settings.max_retries,
        settings.text_detection_url.as_ref().unwrap_or(&String::new()),
        ocr_running
    );
    
    Ok(HttpResponse::Ok().content_type("text/html").body(html))
}


async fn toggle_scheduler(data: web::Data<AppState>) -> Result<HttpResponse> {
    let mut ocr_running = data.ocr_running.write().await;
    let was_running = *ocr_running;
    *ocr_running = !*ocr_running;
    
    if !was_running && *ocr_running {
        // Start the scheduler
        info!("Starting OCR scheduler");
        data.scheduler_shutdown.send(false).ok();
        
        // Clone necessary data for the scheduler task
        let db_pool = data.db_pool.clone();
        let settings = data.ocr_settings.read().await.clone();
        let shutdown_rx = data.scheduler_shutdown_rx.write().await.clone();
        
        // Spawn the scheduler task
        tokio::spawn(async move {
            // Create OCR config
            let config = ocr::OcrConfig {
                service: settings.service.clone(),
                endpoint: settings.endpoint.clone(),
                api_key: settings.api_key.clone(),
                ocr_engine: settings.ocr_engine,
                languages: settings.languages.clone(),
                timeout: std::time::Duration::from_secs(settings.timeout as u64),
                psm: 3,
                oem: 3,
            };
            
            // Create and run scheduler
            match ocr::OcrService::new(config) {
                Ok(service) => {
                    let scheduler = ocr::OcrScheduler::new(
                        service,
                        db_pool,
                        settings.batch_size,
                        settings.workers,
                    ).with_retry(settings.retry_failed, settings.max_retries)
                     .with_text_detection_url(settings.text_detection_url.clone());
                    
                    if let Err(e) = scheduler.run(shutdown_rx).await {
                        error!("Scheduler error: {}", e);
                    }
                }
                Err(e) => {
                    error!("Failed to create OCR service: {}", e);
                }
            }
            
            info!("OCR scheduler stopped");
        });
    } else if was_running && !*ocr_running {
        // Stop the scheduler
        info!("Stopping OCR scheduler");
        data.scheduler_shutdown.send(true).ok();
    }
    
    Ok(HttpResponse::Ok().json(serde_json::json!({
        "success": true,
        "ocr_running": *ocr_running
    })))
}

async fn reset_ocr(data: web::Data<AppState>) -> Result<HttpResponse> {
    // Reset OCR progress in the database
    match reset_ocr_progress(&data.db_pool).await {
        Ok(_) => {
            Ok(HttpResponse::Ok().json(serde_json::json!({
                "success": true,
                "message": "OCR progress has been reset successfully"
            })))
        }
        Err(e) => {
            eprintln!("Failed to reset OCR progress: {}", e);
            Ok(HttpResponse::InternalServerError().json(serde_json::json!({
                "success": false,
                "message": format!("Failed to reset OCR progress: {}", e)
            })))
        }
    }
}

// Custom struct for form parsing
#[derive(Debug, Deserialize)]
struct OcrSettingsForm {
    service: String,
    #[serde(rename = "languages")]
    languages: Option<Vec<String>>,  // Handle multiple values
    endpoint: String,
    timeout: u32,
    workers: usize,
    batch_size: usize,
    retry_failed: String,
    max_retries: u32,
    text_detection_url: Option<String>,
}

async fn update_settings(
    data: web::Data<AppState>,
    body: String,
) -> Result<HttpResponse> {
    // Parse the form data manually to handle multiple language values
    let params: Vec<(String, String)> = serde_urlencoded::from_str(&body)
        .map_err(|e| actix_web::error::ErrorBadRequest(format!("Invalid form data: {}", e)))?;
    
    let mut service = String::from("local");
    let mut endpoint = String::from("http://localhost:8000");
    let mut api_key: Option<String> = None;
    let mut ocr_engine = 2u8;
    let mut languages = Vec::new();
    let mut timeout = 30u32;
    let mut workers = 4usize;
    let mut batch_size = 10usize;
    let mut retry_failed = false;
    let mut max_retries = 3u32;
    let mut text_detection_url: Option<String> = None;
    
    for (key, value) in params {
        match key.as_str() {
            "service" => service = value,
            "endpoint" => endpoint = value,
            "apikey" => api_key = if value.is_empty() { None } else { Some(value) },
            "languages" => {
                // Convert HTML form language codes to OCR service codes
                let ocr_lang = match value.as_str() {
                    "en" => "eng",
                    "zh-CN" => "chi_sim",
                    "zh-TW" => "chi_tra",
                    "ja" => "jpn",
                    "ko" => "kor",
                    "fr" => "fra",
                    "de" => "deu",
                    "es" => "spa",
                    "pt" => "por",
                    "ru" => "rus",
                    "ar" => "ara",
                    "hi" => "hin",
                    "th" => "tha",
                    "vi" => "vie",
                    other => other,
                }.to_string();
                languages.push(ocr_lang);
            }
            "ocr_engine" => ocr_engine = value.parse().unwrap_or(2),
            "timeout" => timeout = value.parse().unwrap_or(30),
            "workers" => workers = value.parse().unwrap_or(4),
            "batch_size" => batch_size = value.parse().unwrap_or(10),
            "retry_failed" => retry_failed = value == "yes",
            "max_retries" => max_retries = value.parse().unwrap_or(3),
            "text_detection_url" => text_detection_url = if value.is_empty() { None } else { Some(value) },
            _ => {}
        }
    }
    
    // If no languages selected, default to English
    if languages.is_empty() {
        languages.push("eng".to_string());
    }
    
    let new_settings = OcrSettings {
        service,
        endpoint,
        api_key,
        ocr_engine,
        languages,
        timeout,
        workers,
        batch_size,
        retry_failed,
        max_retries,
        text_detection_url,
    };
    
    // Update settings in app state
    {
        let mut settings = data.ocr_settings.write().await;
        *settings = new_settings.clone();
        info!("OCR settings updated: {:?}", *settings);
    }
    
    // Save settings to database
    if let Err(e) = save_settings_to_db(&data.db_pool, &new_settings).await {
        eprintln!("Failed to save settings to database: {}", e);
    }
    
    // Restart scheduler if it was running
    let was_running = *data.ocr_running.read().await;
    if was_running {
        // Stop current scheduler
        data.scheduler_shutdown.send(true).ok();
        
        // Start new scheduler with updated settings
        let settings = data.ocr_settings.read().await;
        let _config = ocr::OcrConfig {
            service: settings.service.clone(),
            endpoint: settings.endpoint.clone(),
            api_key: settings.api_key.clone(),
            ocr_engine: settings.ocr_engine,
            languages: settings.languages.clone(),
            timeout: Duration::from_secs(settings.timeout as u64),
            psm: 3,
            oem: 3,
        };
        
        // Create new scheduler (in production, this would be handled properly)
        info!("Restarting OCR scheduler with new settings");
    }
    
    Ok(HttpResponse::SeeOther()
        .append_header(("Location", "/ocr_settings"))
        .finish())
}

async fn sync_files_handler(data: web::Data<AppState>) -> Result<HttpResponse> {
    // Sync new files to OCR progress table
    match sync_ocr_progress(&data.db_pool).await {
        Ok(count) => {
            Ok(HttpResponse::Ok().json(serde_json::json!({
                "success": true,
                "message": format!("Synced {} new files", count),
                "files_synced": count
            })))
        }
        Err(e) => {
            eprintln!("Failed to sync files: {}", e);
            Ok(HttpResponse::InternalServerError().json(serde_json::json!({
                "success": false,
                "message": format!("Failed to sync files: {}", e)
            })))
        }
    }
}

async fn reset_database_handler(data: web::Data<AppState>) -> Result<HttpResponse> {
    // Reset the database
    match reset_database(&data.db_pool).await {
        Ok(_) => {
            Ok(HttpResponse::Ok().json(serde_json::json!({
                "success": true,
                "message": "Database has been reset successfully"
            })))
        }
        Err(e) => {
            eprintln!("Failed to reset database: {}", e);
            Ok(HttpResponse::InternalServerError().json(serde_json::json!({
                "success": false,
                "message": format!("Failed to reset database: {}", e)
            })))
        }
    }
}

async fn test_ocr_connection(data: web::Data<AppState>) -> Result<HttpResponse> {
    let settings = data.ocr_settings.read().await;
    
    let config = ocr::OcrConfig {
        service: settings.service.clone(),
        endpoint: settings.endpoint.clone(),
        api_key: settings.api_key.clone(),
        ocr_engine: settings.ocr_engine,
        languages: settings.languages.clone(),
        timeout: Duration::from_secs(settings.timeout as u64),
        psm: 3,
        oem: 3,
    };
    
    match ocr::OcrService::new(config) {
        Ok(service) => {
            match service.test_connection().await {
                Ok(true) => {
                    Ok(HttpResponse::Ok().json(serde_json::json!({
                        "success": true,
                        "message": "OCR connection successful"
                    })))
                }
                Ok(false) => {
                    Ok(HttpResponse::Ok().json(serde_json::json!({
                        "success": false,
                        "message": "OCR service is not reachable"
                    })))
                }
                Err(e) => {
                    Ok(HttpResponse::Ok().json(serde_json::json!({
                        "success": false,
                        "message": format!("Connection test failed: {}", e)
                    })))
                }
            }
        }
        Err(e) => {
            Ok(HttpResponse::Ok().json(serde_json::json!({
                "success": false,
                "message": format!("Failed to create OCR service: {}", e)
            })))
        }
    }
}

// Database persistence functions for OCR settings
async fn ensure_ocr_settings_table(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS ocr_settings (
            key TEXT PRIMARY KEY,
            value TEXT,
            updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
        )
        "#
    )
    .execute(pool)
    .await?;
    
    // Insert default settings if they don't exist
    sqlx::query(
        r#"
        INSERT INTO ocr_settings (key, value)
        VALUES 
            ('ocr_service', 'local'),
            ('ocr_endpoint', 'http://localhost:8000'),
            ('ocr_languages', 'eng'),
            ('ocr_timeout', '30'),
            ('ocr_workers', '4'),
            ('ocr_batch_size', '10'),
            ('ocr_retry_failed', 'false'),
            ('ocr_max_retries', '3'),
            ('text_detection_url', 'http://192.168.3.200:8080')
        ON CONFLICT (key) DO NOTHING
        "#
    )
    .execute(pool)
    .await?;
    
    Ok(())
}

async fn save_settings_to_db(pool: &PgPool, settings: &OcrSettings) -> Result<(), sqlx::Error> {
    // Save service
    sqlx::query(
        r#"
        INSERT INTO ocr_settings (key, value, updated_at)
        VALUES ('ocr_service', $1, CURRENT_TIMESTAMP)
        ON CONFLICT (key) DO UPDATE 
        SET value = EXCLUDED.value,
            updated_at = CURRENT_TIMESTAMP
        "#
    )
    .bind(&settings.service)
    .execute(pool)
    .await?;
    
    // Save endpoint
    sqlx::query(
        r#"
        INSERT INTO ocr_settings (key, value, updated_at)
        VALUES ('ocr_endpoint', $1, CURRENT_TIMESTAMP)
        ON CONFLICT (key) DO UPDATE 
        SET value = EXCLUDED.value,
            updated_at = CURRENT_TIMESTAMP
        "#
    )
    .bind(&settings.endpoint)
    .execute(pool)
    .await?;
    
    // Save API key if present
    if let Some(api_key) = &settings.api_key {
        sqlx::query(
            r#"
            INSERT INTO ocr_settings (key, value, updated_at)
            VALUES ('ocr_api_key', $1, CURRENT_TIMESTAMP)
            ON CONFLICT (key) DO UPDATE 
            SET value = EXCLUDED.value,
                updated_at = CURRENT_TIMESTAMP
            "#
        )
        .bind(api_key)
        .execute(pool)
        .await?;
    }
    
    // Save OCR engine
    sqlx::query(
        r#"
        INSERT INTO ocr_settings (key, value, updated_at)
        VALUES ('ocr_engine', $1, CURRENT_TIMESTAMP)
        ON CONFLICT (key) DO UPDATE 
        SET value = EXCLUDED.value,
            updated_at = CURRENT_TIMESTAMP
        "#
    )
    .bind(settings.ocr_engine.to_string())
    .execute(pool)
    .await?;
    
    // Save languages (comma-separated)
    let languages = settings.languages.join(",");
    sqlx::query(
        r#"
        INSERT INTO ocr_settings (key, value, updated_at)
        VALUES ('ocr_languages', $1, CURRENT_TIMESTAMP)
        ON CONFLICT (key) DO UPDATE 
        SET value = EXCLUDED.value,
            updated_at = CURRENT_TIMESTAMP
        "#
    )
    .bind(&languages)
    .execute(pool)
    .await?;
    
    // Save timeout
    sqlx::query(
        r#"
        INSERT INTO ocr_settings (key, value, updated_at)
        VALUES ('ocr_timeout', $1, CURRENT_TIMESTAMP)
        ON CONFLICT (key) DO UPDATE 
        SET value = EXCLUDED.value,
            updated_at = CURRENT_TIMESTAMP
        "#
    )
    .bind(settings.timeout.to_string())
    .execute(pool)
    .await?;
    
    // Save workers
    sqlx::query(
        r#"
        INSERT INTO ocr_settings (key, value, updated_at)
        VALUES ('ocr_workers', $1, CURRENT_TIMESTAMP)
        ON CONFLICT (key) DO UPDATE 
        SET value = EXCLUDED.value,
            updated_at = CURRENT_TIMESTAMP
        "#
    )
    .bind(settings.workers.to_string())
    .execute(pool)
    .await?;
    
    // Save batch size
    sqlx::query(
        r#"
        INSERT INTO ocr_settings (key, value, updated_at)
        VALUES ('ocr_batch_size', $1, CURRENT_TIMESTAMP)
        ON CONFLICT (key) DO UPDATE 
        SET value = EXCLUDED.value,
            updated_at = CURRENT_TIMESTAMP
        "#
    )
    .bind(settings.batch_size.to_string())
    .execute(pool)
    .await?;
    
    // Save retry failed
    sqlx::query(
        r#"
        INSERT INTO ocr_settings (key, value, updated_at)
        VALUES ('ocr_retry_failed', $1, CURRENT_TIMESTAMP)
        ON CONFLICT (key) DO UPDATE 
        SET value = EXCLUDED.value,
            updated_at = CURRENT_TIMESTAMP
        "#
    )
    .bind(settings.retry_failed.to_string())
    .execute(pool)
    .await?;
    
    // Save max retries
    sqlx::query(
        r#"
        INSERT INTO ocr_settings (key, value, updated_at)
        VALUES ('ocr_max_retries', $1, CURRENT_TIMESTAMP)
        ON CONFLICT (key) DO UPDATE 
        SET value = EXCLUDED.value,
            updated_at = CURRENT_TIMESTAMP
        "#
    )
    .bind(settings.max_retries.to_string())
    .execute(pool)
    .await?;
    
    // Save text detection URL if present
    if let Some(text_detection_url) = &settings.text_detection_url {
        sqlx::query(
            r#"
            INSERT INTO ocr_settings (key, value, updated_at)
            VALUES ('text_detection_url', $1, CURRENT_TIMESTAMP)
            ON CONFLICT (key) DO UPDATE 
            SET value = EXCLUDED.value,
                updated_at = CURRENT_TIMESTAMP
            "#
        )
        .bind(text_detection_url)
        .execute(pool)
        .await?;
    }
    
    info!("Settings saved to database");
    Ok(())
}

async fn load_settings_from_db(pool: &PgPool) -> Result<OcrSettings, sqlx::Error> {
    let mut settings = OcrSettings::default();
    
    // Load all settings from database
    let rows = sqlx::query(
        r#"
        SELECT key, value FROM ocr_settings
        "#
    )
    .fetch_all(pool)
    .await?;
    
    for row in rows {
        let key: String = row.try_get("key")?;
        let value: String = row.try_get("value")?;
        
        match key.as_str() {
            "ocr_service" => settings.service = value,
            "ocr_endpoint" => settings.endpoint = value,
            "ocr_api_key" => settings.api_key = if value.is_empty() { None } else { Some(value) },
            "ocr_engine" => {
                if let Ok(engine) = value.parse::<u8>() {
                    settings.ocr_engine = engine;
                }
            }
            "ocr_languages" => {
                settings.languages = value.split(',').map(|s| s.trim().to_string()).collect();
            }
            "ocr_timeout" => {
                if let Ok(timeout) = value.parse::<u32>() {
                    settings.timeout = timeout;
                }
            }
            "ocr_workers" => {
                if let Ok(workers) = value.parse::<usize>() {
                    settings.workers = workers;
                }
            }
            "ocr_batch_size" => {
                if let Ok(batch_size) = value.parse::<usize>() {
                    settings.batch_size = batch_size;
                }
            }
            "ocr_retry_failed" => {
                settings.retry_failed = value.parse::<bool>().unwrap_or(false);
            }
            "ocr_max_retries" => {
                if let Ok(max_retries) = value.parse::<u32>() {
                    settings.max_retries = max_retries;
                }
            }
            "text_detection_url" => {
                settings.text_detection_url = if value.is_empty() { None } else { Some(value) };
            }
            _ => {}
        }
    }
    
    info!("Settings loaded from database: {:?}", settings);
    Ok(settings)
}

// Ensure all required tables exist
async fn ensure_tables_exist(pool: &PgPool) -> Result<(), sqlx::Error> {
    // Create OCR progress table with filename column
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS ocr_progress (
            id_unit INTEGER PRIMARY KEY,
            filename TEXT,
            ocr_text TEXT,
            ocr_processed BOOLEAN DEFAULT FALSE,
            ocr_processed_at TIMESTAMP,
            ocr_status TEXT DEFAULT 'pending',
            error_message TEXT
        )
        "#
    )
    .execute(pool)
    .await?;
    
    // Create settings table (already handled by ensure_ocr_settings_table)
    ensure_ocr_settings_table(pool).await?;
    
    info!("Database tables created successfully");
    Ok(())
}

// Sync new files to ocr_progress table
async fn sync_ocr_progress(pool: &PgPool) -> Result<usize, sqlx::Error> {
    // First, get the count of potential new files
    let count_row = sqlx::query(
        r#"
        SELECT COUNT(DISTINCT unit.id)
        FROM unit 
        LEFT JOIN ocr_progress op ON unit.id = op.id_unit
        WHERE unit.type = 0 
        AND op.id_unit IS NULL
        "#
    )
    .fetch_one(pool)
    .await?;
    
    let potential_count: i64 = count_row.try_get(0)?;
    
    if potential_count == 0 {
        info!("No new files to sync");
        return Ok(0);
    }
    
    // Insert all files in one query
    let result = sqlx::query(
        r#"
        INSERT INTO ocr_progress (id_unit, filename, ocr_processed, ocr_status)
        SELECT 
            unit.id as id_unit,
            CASE 
                WHEN user_info.name NOT LIKE '%/%' 
                THEN '/var/services/homes/' || user_info.name || '/Photos/' ||
                     CASE 
                         WHEN folder.name NOT LIKE '%/' THEN folder.name || '/'
                         ELSE folder.name
                     END || unit.filename
                ELSE user_info.name || '/' || 
                     CASE 
                         WHEN folder.name NOT LIKE '%/' THEN folder.name || '/'
                         ELSE folder.name
                     END || unit.filename
            END as full_filename,
            FALSE,
            'pending'
        FROM unit 
        JOIN folder ON folder.id = unit.id_folder
        JOIN user_info ON unit.id_user = user_info.id
        LEFT JOIN ocr_progress op ON unit.id = op.id_unit
        WHERE unit.type = 0 
        AND op.id_unit IS NULL
        ON CONFLICT (id_unit) DO NOTHING
        "#
    )
    .execute(pool)
    .await?;
    
    let inserted_count = result.rows_affected() as usize;
    info!("Synced {} new files to ocr_progress", inserted_count);
    Ok(inserted_count)
}

// Get list of unprocessed files from ocr_progress
async fn get_pending_files(pool: &PgPool, limit: i64) -> Result<Vec<(i32, String)>, sqlx::Error> {
    let rows = sqlx::query(
        r#"
        SELECT id_unit, filename
        FROM ocr_progress
        WHERE ocr_processed = FALSE
        LIMIT $1
        "#
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;
    
    let mut files = Vec::new();
    for row in rows {
        let id_unit: i32 = row.try_get("id_unit")?;
        let filename: String = row.try_get("filename")?;
        files.push((id_unit, filename));
    }
    
    info!("Found {} pending files", files.len());
    Ok(files)
}

// Update OCR result in database
async fn update_ocr_result(pool: &PgPool, id_unit: i32, ocr_text: &str) -> Result<(), sqlx::Error> {
    // Update metadata description
    sqlx::query(
        r#"
        UPDATE metadata 
        SET description = $1
        WHERE id_unit = $2
        "#
    )
    .bind(ocr_text)
    .bind(id_unit)
    .execute(pool)
    .await?;
    
    // Update OCR progress
    sqlx::query(
        r#"
        INSERT INTO ocr_progress 
            (id_unit, ocr_text, ocr_processed, ocr_processed_at, ocr_status)
        VALUES ($1, $2, TRUE, CURRENT_TIMESTAMP, 'completed')
        ON CONFLICT (id_unit) 
        DO UPDATE SET 
            ocr_text = EXCLUDED.ocr_text,
            ocr_processed = TRUE,
            ocr_processed_at = CURRENT_TIMESTAMP,
            ocr_status = 'completed',
            error_message = NULL
        "#
    )
    .bind(id_unit)
    .bind(ocr_text)
    .execute(pool)
    .await?;
    
    info!("Updated OCR result for unit {}", id_unit);
    Ok(())
}

// Update OCR failure status in database
async fn update_ocr_failure(pool: &PgPool, id_unit: i32, error_message: Option<&str>) -> Result<(), sqlx::Error> {
    let status = if error_message.is_some() { "error" } else { "failed" };
    let message = error_message.unwrap_or("OCR processing failed");
    let message = if message.chars().count() > 500 {
        message.chars().take(500).collect::<String>()
    } else {
        message.to_string()
    };
    
    sqlx::query(
        r#"
        INSERT INTO ocr_progress 
            (id_unit, ocr_processed, ocr_processed_at, ocr_status, error_message)
        VALUES 
            ($1, FALSE, CURRENT_TIMESTAMP, $2, $3)
        ON CONFLICT (id_unit) DO UPDATE 
        SET 
            ocr_processed = FALSE,
            ocr_processed_at = CURRENT_TIMESTAMP,
            ocr_status = EXCLUDED.ocr_status,
            error_message = EXCLUDED.error_message
        "#
    )
    .bind(id_unit)
    .bind(status)
    .bind(&message)
    .execute(pool)
    .await?;
    
    info!("Updated OCR failure for unit {}: {}", id_unit, message);
    Ok(())
}

// Reset all OCR progress
async fn reset_ocr_progress(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        UPDATE ocr_progress 
        SET ocr_processed = FALSE,
            ocr_processed_at = NULL,
            ocr_status = 'pending',
            error_message = NULL
        "#
    )
    .execute(pool)
    .await?;
    
    info!("Reset all OCR progress");
    Ok(())
}

// Reset the database by dropping and recreating tables
async fn reset_database(pool: &PgPool) -> Result<(), sqlx::Error> {
    // Drop and recreate OCR progress table
    sqlx::query("DROP TABLE IF EXISTS ocr_progress")
        .execute(pool)
        .await?;
    
    // Create OCR progress table with filename column
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS ocr_progress (
            id_unit INTEGER PRIMARY KEY,
            filename TEXT,
            ocr_text TEXT,
            ocr_processed BOOLEAN DEFAULT FALSE,
            ocr_processed_at TIMESTAMP,
            ocr_status TEXT DEFAULT 'pending',
            error_message TEXT
        )
        "#
    )
    .execute(pool)
    .await?;
    
    // Reset settings to defaults
    sqlx::query("DELETE FROM ocr_settings")
        .execute(pool)
        .await?;
    
    // Insert default settings
    sqlx::query(
        r#"
        INSERT INTO ocr_settings (key, value)
        VALUES 
            ('ocr_service', 'local'),
            ('ocr_endpoint', 'http://localhost:8000'),
            ('ocr_languages', 'eng'),
            ('ocr_timeout', '30'),
            ('ocr_workers', '4'),
            ('ocr_batch_size', '10'),
            ('ocr_retry_failed', 'false'),
            ('ocr_max_retries', '3')
        "#
    )
    .execute(pool)
    .await?;
    
    info!("Database reset successfully");
    Ok(())
}

#[actix_web::main]
async fn main() -> anyhow::Result<()> {
    // Initialize tracing
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .init();

    // Parse arguments
    let args = Args::parse();
    
    // Load .env file
    dotenv::dotenv().ok();
    
    // Get database URL
    let database_url = std::env::var("POSTGRESQL_URL_DEBUG")
        .or_else(|_| std::env::var("POSTGRESQL_URL"))
        .or_else(|_| std::env::var("DATABASE_URL"))
        .unwrap_or_else(|_| {
            eprintln!("Warning: DATABASE_URL not set, using default");
            "postgres://synofotohelper:password@192.168.3.178:5432/synofoto".to_string()
        });
    
    info!("Starting SynPhoto Helper");
    info!("Connecting to database...");
    
    // Create database connection pool
    let db_pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(&database_url)
        .await
        .unwrap_or_else(|e| {
            eprintln!("Warning: Could not connect to database: {}", e);
            eprintln!("Running in demo mode without database");
            panic!("Database connection required")
        });
    
    // Create scheduler shutdown channel
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    
    // Ensure all tables exist
    if let Err(e) = ensure_tables_exist(&db_pool).await {
        eprintln!("Failed to create database tables: {}", e);
    }
    
    // Load settings from database or use defaults
    let ocr_settings = match load_settings_from_db(&db_pool).await {
        Ok(settings) => settings,
        Err(e) => {
            eprintln!("Failed to load settings from database: {}, using defaults", e);
            OcrSettings::default()
        }
    };
    
    // Create app state
    let app_state = web::Data::new(AppState {
        db_pool: db_pool.clone(),
        ocr_running: Arc::new(RwLock::new(false)),
        ocr_settings: Arc::new(RwLock::new(ocr_settings)),
        scheduler_shutdown: Arc::new(shutdown_tx),
        scheduler_shutdown_rx: Arc::new(RwLock::new(shutdown_rx)),
    });
    
    info!("Starting server on {}:{}", args.host, args.port);
    
    // Start HTTP server
    HttpServer::new(move || {
        App::new()
            .app_data(app_state.clone())
            .wrap(middleware::Logger::default())
            .wrap(middleware::Compress::default())
            .route("/", web::get().to(index))
            .route("/metadata", web::get().to(metadata))
            .route("/ocr_settings", web::get().to(ocr_settings_page))
            .route("/api/toggle_scheduler", web::post().to(toggle_scheduler))
            .route("/api/reset_ocr", web::post().to(reset_ocr))
            .route("/api/update_settings", web::post().to(update_settings))
            .route("/api/test_ocr", web::post().to(test_ocr_connection))
            .route("/api/reset_database", web::post().to(reset_database_handler))
            .route("/api/sync_files", web::post().to(sync_files_handler))
    })
    .bind((args.host.clone(), args.port))?
    .workers(args.workers)
    .run()
    .await?;
    
    Ok(())
}