use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use mime_guess::MimeGuess;
use serde::Deserialize;
use tokio::task;

use crate::domain::{AnalyzeItemPhotoInput, ItemPhotoAnalysisSuggestion};
use crate::error::{AppError, AppResult};
use crate::infra::private_fs;

const DEFAULT_CODEX_BIN: &str = "codex";
const DEFAULT_CODEX_MODEL: &str = "gpt-5.4";
const OUTPUT_SCHEMA: &str = r#"{
  "type": "object",
  "additionalProperties": false,
  "properties": {
    "name": { "type": ["string", "null"] },
    "category": { "type": ["string", "null"] },
    "subcategory": { "type": ["string", "null"] },
    "brand": { "type": ["string", "null"] },
    "size": { "type": ["string", "null"] },
    "color_primary": { "type": ["string", "null"] },
    "color_secondary": { "type": ["string", "null"] },
    "material": { "type": ["string", "null"] },
    "season": { "type": ["string", "null"] },
    "usage_contexts": {
      "type": "array",
      "items": { "type": "string" }
    },
    "formality": { "type": ["string", "null"] },
    "status": { "type": ["string", "null"] },
    "lifecycle_state": { "type": ["string", "null"] },
    "remembered_last_used": { "type": ["string", "null"] },
    "recorded_use_dates": {
      "type": "array",
      "items": { "type": "string" }
    },
    "production_date": { "type": ["string", "null"] },
    "acquired_on": { "type": ["string", "null"] },
    "purchase_price": { "type": ["number", "null"] },
    "acquisition_source": { "type": ["string", "null"] },
    "provenance_type": { "type": ["string", "null"] },
    "care_instructions": { "type": ["string", "null"] },
    "last_cleaned_on": { "type": ["string", "null"] },
    "last_repaired_on": { "type": ["string", "null"] },
    "needs_repair": { "type": ["boolean", "null"] },
    "condition_level": { "type": ["string", "null"] },
    "condition_issues": {
      "type": "array",
      "items": { "type": "string" }
    },
    "fit_notes": { "type": ["string", "null"] },
    "alteration_notes": { "type": ["string", "null"] },
    "notes": { "type": ["string", "null"] },
    "summary": { "type": "string" },
    "warnings": {
      "type": "array",
      "items": { "type": "string" }
    }
  },
  "required": [
    "name",
    "category",
    "subcategory",
    "brand",
    "size",
    "color_primary",
    "color_secondary",
    "material",
    "season",
    "usage_contexts",
    "formality",
    "status",
    "lifecycle_state",
    "remembered_last_used",
    "recorded_use_dates",
    "production_date",
    "acquired_on",
    "purchase_price",
    "acquisition_source",
    "provenance_type",
    "care_instructions",
    "last_cleaned_on",
    "last_repaired_on",
    "needs_repair",
    "condition_level",
    "condition_issues",
    "fit_notes",
    "alteration_notes",
    "notes",
    "summary",
    "warnings"
  ]
}"#;

const ANALYSIS_PROMPT: &str = r#"Analyze the attached photo of a single wardrobe item.

Return only conservative structured suggestions for the item card.

Rules:
- Do not invent details that are not visually grounded.
- If a field is unclear, return null.
- Keep text concise and user-facing.
- `name` should be a short item title if the garment is identifiable.
- `category` should be a broad wardrobe category such as Outerwear, Tops, Bottoms, Footwear, Accessories, Bags, Formalwear, Activewear, Swimwear, Sleepwear, or Other when appropriate.
- `usage_contexts` may include seasonal or activity contexts such as winter, summer, skiing, tennis, or swimming when they are visually justified.
- `condition_level` and `condition_issues` should only mention clearly visible wear or damage.
- `summary` must explain in one short sentence what the model believes is visible.
- `warnings` should contain short strings for ambiguity or uncertainty.
- Return valid JSON matching the provided schema and nothing else in the final answer."#;

#[derive(Debug, Clone)]
pub struct CodexItemAnalyzer {
    command_path: PathBuf,
    work_root: PathBuf,
}

#[derive(Debug, Deserialize)]
struct RawItemPhotoAnalysisSuggestion {
    name: Option<String>,
    category: Option<String>,
    subcategory: Option<String>,
    brand: Option<String>,
    size: Option<String>,
    color_primary: Option<String>,
    color_secondary: Option<String>,
    material: Option<String>,
    season: Option<String>,
    #[serde(default)]
    usage_contexts: Vec<String>,
    formality: Option<String>,
    status: Option<String>,
    lifecycle_state: Option<String>,
    remembered_last_used: Option<String>,
    #[serde(default)]
    recorded_use_dates: Vec<String>,
    production_date: Option<String>,
    acquired_on: Option<String>,
    purchase_price: Option<f64>,
    acquisition_source: Option<String>,
    provenance_type: Option<String>,
    care_instructions: Option<String>,
    last_cleaned_on: Option<String>,
    last_repaired_on: Option<String>,
    needs_repair: Option<bool>,
    condition_level: Option<String>,
    #[serde(default)]
    condition_issues: Vec<String>,
    fit_notes: Option<String>,
    alteration_notes: Option<String>,
    notes: Option<String>,
    summary: String,
    warnings: Vec<String>,
}

impl CodexItemAnalyzer {
    pub fn new(work_root: PathBuf) -> Self {
        Self {
            command_path: PathBuf::from(DEFAULT_CODEX_BIN),
            work_root,
        }
    }

    pub fn with_command(work_root: PathBuf, command_path: PathBuf) -> Self {
        Self {
            command_path,
            work_root,
        }
    }

    pub async fn check_ready(&self) -> AppResult<String> {
        let analyzer = self.clone();
        task::spawn_blocking(move || analyzer.check_ready_blocking())
            .await
            .map_err(|error| AppError::config(format!("wait for codex readiness check: {error}")))?
    }

    pub async fn analyze_upload(
        &self,
        input: AnalyzeItemPhotoInput,
    ) -> AppResult<ItemPhotoAnalysisSuggestion> {
        let analyzer = self.clone();
        task::spawn_blocking(move || analyzer.analyze_upload_blocking(input))
            .await
            .map_err(|error| AppError::config(format!("wait for codex photo analysis: {error}")))?
    }

    pub async fn analyze_path(
        &self,
        image_path: PathBuf,
    ) -> AppResult<ItemPhotoAnalysisSuggestion> {
        let analyzer = self.clone();
        task::spawn_blocking(move || analyzer.analyze_path_blocking(image_path))
            .await
            .map_err(|error| AppError::config(format!("wait for codex photo analysis: {error}")))?
    }

    fn check_ready_blocking(&self) -> AppResult<String> {
        let output = Command::new(&self.command_path)
            .arg("login")
            .arg("status")
            .output()
            .map_err(|error| {
                AppError::io(
                    format!(
                        "run `{}` to check codex login status",
                        self.command_path.display()
                    ),
                    error,
                )
            })?;

        if output.status.success() {
            let message = String::from_utf8_lossy(&output.stdout).trim().to_string();
            Ok(if message.is_empty() {
                "codex login status succeeded".to_string()
            } else {
                message
            })
        } else {
            Err(AppError::config(format!(
                "codex login status failed: {}",
                summarize_process_output(&output.stdout, &output.stderr)
            )))
        }
    }

    fn analyze_upload_blocking(
        &self,
        input: AnalyzeItemPhotoInput,
    ) -> AppResult<ItemPhotoAnalysisSuggestion> {
        if !input.mime_type.starts_with("image/") {
            return Err(AppError::invalid_argument(format!(
                "photo analysis only supports image uploads, got `{}`",
                input.mime_type
            )));
        }

        let run_root = self.prepare_run_root()?;
        let extension = choose_extension(input.original_filename.as_deref(), &input.mime_type);
        let image_path = run_root.join(format!("item-photo.{extension}"));
        private_fs::write_new(&image_path, &input.bytes).map_err(|error| {
            AppError::io(
                format!("write analysis image {}", image_path.display()),
                error,
            )
        })?;

        self.run_analysis(&run_root, &image_path)
    }

    fn analyze_path_blocking(&self, image_path: PathBuf) -> AppResult<ItemPhotoAnalysisSuggestion> {
        if !image_path.is_file() {
            return Err(AppError::invalid_argument("image file does not exist"));
        }

        let mime_type = MimeGuess::from_path(&image_path)
            .first_raw()
            .unwrap_or("application/octet-stream");
        if !mime_type.starts_with("image/") {
            return Err(AppError::invalid_argument(format!(
                "photo analysis only supports image files, got `{mime_type}`"
            )));
        }

        let run_root = self.prepare_run_root()?;
        self.run_analysis(&run_root, &image_path)
    }

    fn prepare_run_root(&self) -> AppResult<PathBuf> {
        let run_root = self.work_root.join(format!("analysis-{}", unique_suffix()));
        private_fs::create_dir_all(&self.work_root)
            .and_then(|()| private_fs::create_dir_all(&run_root))
            .map_err(|error| {
                AppError::io(
                    format!("create codex analysis directory {}", run_root.display()),
                    error,
                )
            })?;
        Ok(run_root)
    }

    fn run_analysis(
        &self,
        run_root: &Path,
        image_path: &Path,
    ) -> AppResult<ItemPhotoAnalysisSuggestion> {
        let schema_path = run_root.join("schema.json");
        let output_path = run_root.join("result.json");
        private_fs::write_new(&schema_path, OUTPUT_SCHEMA.as_bytes()).map_err(|error| {
            AppError::io(
                format!("write codex output schema {}", schema_path.display()),
                error,
            )
        })?;

        let mut command = Command::new(&self.command_path);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // SAFETY: the child changes only its own mask via the async-signal-safe umask syscall.
            unsafe {
                command.pre_exec(|| {
                    libc::umask(0o077);
                    Ok(())
                });
            }
        }
        let output = command
            .arg("exec")
            .arg("--ignore-user-config")
            .arg("--ignore-rules")
            .arg("--skip-git-repo-check")
            .arg("--ephemeral")
            .arg("--sandbox")
            .arg("read-only")
            .arg("--color")
            .arg("never")
            .arg("-m")
            .arg(DEFAULT_CODEX_MODEL)
            .arg("--image")
            .arg(image_path)
            .arg("--output-schema")
            .arg(&schema_path)
            .arg("--output-last-message")
            .arg(&output_path)
            .arg(ANALYSIS_PROMPT)
            .current_dir(run_root)
            .output()
            .map_err(|error| {
                AppError::io(
                    format!(
                        "run codex photo analysis via {}",
                        self.command_path.display()
                    ),
                    error,
                )
            })?;

        if !output.status.success() {
            return Err(AppError::config(format!(
                "codex photo analysis failed: {}",
                summarize_process_output(&output.stdout, &output.stderr)
            )));
        }

        let mut raw = String::new();
        private_fs::open_read(&output_path)
            .and_then(|mut file| file.read_to_string(&mut raw))
            .map_err(|error| {
                AppError::io(
                    format!("read codex analysis result {}", output_path.display()),
                    error,
                )
            })?;

        let parsed: RawItemPhotoAnalysisSuggestion = serde_json::from_str(&raw)
            .map_err(|error| AppError::config(format!("parse codex analysis JSON: {error}")))?;

        Ok(ItemPhotoAnalysisSuggestion {
            name: parsed.name,
            category: parsed.category,
            subcategory: parsed.subcategory,
            brand: parsed.brand,
            size: parsed.size,
            color_primary: parsed.color_primary,
            color_secondary: parsed.color_secondary,
            material: parsed.material,
            season: parsed.season,
            usage_contexts: parsed.usage_contexts,
            formality: parsed.formality,
            status: parsed.status,
            lifecycle_state: parsed.lifecycle_state,
            remembered_last_used: parsed.remembered_last_used,
            recorded_use_dates: parsed.recorded_use_dates,
            production_date: parsed.production_date,
            acquired_on: parsed.acquired_on,
            purchase_price: parsed.purchase_price,
            acquisition_source: parsed.acquisition_source,
            provenance_type: parsed.provenance_type,
            care_instructions: parsed.care_instructions,
            last_cleaned_on: parsed.last_cleaned_on,
            last_repaired_on: parsed.last_repaired_on,
            needs_repair: parsed.needs_repair,
            condition_level: parsed.condition_level,
            condition_issues: parsed.condition_issues,
            fit_notes: parsed.fit_notes,
            alteration_notes: parsed.alteration_notes,
            notes: parsed.notes,
            summary: parsed.summary,
            warnings: parsed.warnings,
        }
        .normalized())
    }
}

fn choose_extension(original_filename: Option<&str>, mime_type: &str) -> String {
    original_filename
        .and_then(|value| Path::new(value).extension())
        .and_then(|value| value.to_str())
        .filter(|value| !value.trim().is_empty())
        .map(|value| value.to_string())
        .or_else(|| {
            mime_type
                .rsplit('/')
                .next()
                .filter(|value| !value.trim().is_empty())
                .map(str::to_string)
        })
        .unwrap_or_else(|| "img".to_string())
}

fn summarize_process_output(stdout: &[u8], stderr: &[u8]) -> String {
    let stderr = String::from_utf8_lossy(stderr).trim().to_string();
    if !stderr.is_empty() {
        return truncate_message(&stderr);
    }

    let stdout = String::from_utf8_lossy(stdout).trim().to_string();
    if !stdout.is_empty() {
        return truncate_message(&stdout);
    }

    "process exited without a detailed error message".to_string()
}

fn truncate_message(message: &str) -> String {
    const LIMIT: usize = 400;
    if message.len() <= LIMIT {
        message.to_string()
    } else {
        format!("{}...", &message[..LIMIT])
    }
}

fn unique_suffix() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);

    format!("{millis}-{counter}")
}
