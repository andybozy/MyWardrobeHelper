(() => {
  const form = document.getElementById("item-photo-analysis-form");
  if (!form) {
    return;
  }

  const input = document.getElementById("item-photo-analysis-input");
  const status = document.getElementById("item-photo-analysis-status");
  const warnings = document.getElementById("item-photo-analysis-warnings");
  const endpoint = form.dataset.analysisEndpoint;
  const analysisCsrfToken = form.dataset.csrfToken;
  const bootstrapPrompt = document.getElementById(
    "item-suggestion-bootstrap-prompt",
  );
  const copyButton = document.getElementById("item-suggestion-copy-button");
  const importForm = document.getElementById("item-suggestion-import-form");
  const importInput = document.getElementById("item-suggestion-import-input");
  const importEndpoint = importForm ? importForm.dataset.importEndpoint : "";
  const importCsrfToken = importForm ? importForm.dataset.csrfToken : "";

  const fieldMap = {
    name: "input[name='name']",
    category: "input[name='category']",
    subcategory: "input[name='subcategory']",
    brand: "input[name='brand']",
    size: "input[name='size']",
    color_primary: "input[name='color_primary']",
    color_secondary: "input[name='color_secondary']",
    material: "input[name='material']",
    season: "input[name='season']",
    usage_contexts: "textarea[name='usage_contexts']",
    formality: "input[name='formality']",
    status: "input[name='status']",
    lifecycle_state: "input[name='lifecycle_state']",
    remembered_last_used: "input[name='remembered_last_used']",
    recorded_use_dates: "textarea[name='recorded_use_dates']",
    production_date: "input[name='production_date']",
    acquired_on: "input[name='acquired_on']",
    purchase_price: "input[name='purchase_price']",
    acquisition_source: "input[name='acquisition_source']",
    provenance_type: "input[name='provenance_type']",
    care_instructions: "textarea[name='care_instructions']",
    last_cleaned_on: "input[name='last_cleaned_on']",
    last_repaired_on: "input[name='last_repaired_on']",
    needs_repair: "input[name='needs_repair']",
    condition_level: "input[name='condition_level']",
    condition_issues: "textarea[name='condition_issues']",
    fit_notes: "textarea[name='fit_notes']",
    alteration_notes: "textarea[name='alteration_notes']",
    notes: "textarea[name='notes']",
  };

  const arrayFields = new Set([
    "usage_contexts",
    "recorded_use_dates",
    "condition_issues",
  ]);
  const booleanFields = new Set(["needs_repair"]);

  function updateWarnings(items) {
    warnings.innerHTML = "";
    if (!Array.isArray(items) || items.length === 0) {
      return;
    }

    items.forEach((warning) => {
      const li = document.createElement("li");
      li.textContent = warning;
      warnings.appendChild(li);
    });
  }

  function applySuggestion(suggestion) {
    Object.entries(fieldMap).forEach(([key, selector]) => {
      const value = suggestion[key];
      if (arrayFields.has(key)) {
        if (!Array.isArray(value) || value.length === 0) {
          return;
        }
      } else if (booleanFields.has(key)) {
        if (typeof value !== "boolean") {
          return;
        }
      } else if (typeof value !== "string" || value.trim() === "") {
        return;
      }

      const element = document.querySelector(selector);
      if (element) {
        if (booleanFields.has(key)) {
          element.checked = value;
        } else {
          element.value = arrayFields.has(key) ? value.join(", ") : value;
        }
      }
    });
  }

  async function runAnalysis() {
    if (!endpoint) {
      status.textContent = "Photo analysis endpoint is not configured.";
      return;
    }

    if (!analysisCsrfToken) {
      status.textContent = "Reload the page to continue.";
      return;
    }

    const file = input.files && input.files[0];
    if (!file) {
      status.textContent = "Choose an image first.";
      updateWarnings([]);
      return;
    }

    const body = new FormData();
    body.append("file", file);

    status.textContent = "Analyzing photo with Codex...";
    updateWarnings([]);

    try {
      const response = await fetch(endpoint, {
        method: "POST",
        mode: "same-origin",
        headers: { "X-CSRF-Token": analysisCsrfToken },
        body,
      });

      const payload = await response.json().catch(() => null);
      if (!response.ok) {
        const message =
          payload &&
          payload.error &&
          typeof payload.error.message === "string"
            ? payload.error.message
            : `Photo analysis failed with HTTP ${response.status}.`;
        throw new Error(message);
      }

      const suggestion = payload && payload.suggestion ? payload.suggestion : null;
      if (!suggestion) {
        throw new Error("Photo analysis did not return a suggestion payload.");
      }

      applySuggestion(suggestion);
      status.textContent = suggestion.summary || "Photo analysis completed.";
      updateWarnings(suggestion.warnings || []);
    } catch (error) {
      status.textContent =
        error instanceof Error ? error.message : "Photo analysis failed.";
      updateWarnings([]);
    }
  }

  async function copyBootstrapPrompt() {
    if (!bootstrapPrompt) {
      status.textContent = "ChatGPT bootstrap prompt is not available.";
      return;
    }

    try {
      await navigator.clipboard.writeText(bootstrapPrompt.value);
      status.textContent =
        "Copied the reusable ChatGPT bootstrap prompt to the clipboard.";
    } catch (error) {
      bootstrapPrompt.focus();
      bootstrapPrompt.select();
      status.textContent =
        error instanceof Error
          ? error.message
          : "Copy the bootstrap prompt manually from the text area.";
    }
  }

  async function runImport() {
    if (!importEndpoint) {
      status.textContent = "Suggestion import endpoint is not configured.";
      return;
    }

    if (!importCsrfToken) {
      status.textContent = "Reload the page to continue.";
      return;
    }

    const content = importInput && typeof importInput.value === "string"
      ? importInput.value.trim()
      : "";
    if (!content) {
      status.textContent = "Paste a ChatGPT response first.";
      updateWarnings([]);
      return;
    }

    status.textContent = "Importing pasted suggestion...";
    updateWarnings([]);

    try {
      const response = await fetch(importEndpoint, {
        method: "POST",
        mode: "same-origin",
        headers: {
          "Content-Type": "application/json",
          "X-CSRF-Token": importCsrfToken,
        },
        body: JSON.stringify({ content }),
      });

      const payload = await response.json().catch(() => null);
      if (!response.ok) {
        const message =
          payload &&
          payload.error &&
          typeof payload.error.message === "string"
            ? payload.error.message
            : `Suggestion import failed with HTTP ${response.status}.`;
        throw new Error(message);
      }

      const suggestion = payload && payload.suggestion ? payload.suggestion : null;
      if (!suggestion) {
        throw new Error("Suggestion import did not return a suggestion payload.");
      }

      applySuggestion(suggestion);
      status.textContent = suggestion.summary || "Suggestion import completed.";
      updateWarnings(suggestion.warnings || []);
    } catch (error) {
      status.textContent =
        error instanceof Error ? error.message : "Suggestion import failed.";
      updateWarnings([]);
    }
  }

  form.addEventListener("submit", (event) => {
    event.preventDefault();
    void runAnalysis();
  });

  input.addEventListener("change", () => {
    if (input.files && input.files.length > 0) {
      void runAnalysis();
    }
  });

  if (copyButton) {
    copyButton.addEventListener("click", () => {
      void copyBootstrapPrompt();
    });
  }

  if (importForm) {
    importForm.addEventListener("submit", (event) => {
      event.preventDefault();
      void runImport();
    });
  }
})();
