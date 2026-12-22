import {
  PDFCheckBox,
  PDFDict,
  PDFDropdown,
  PDFName,
  PDFOptionList,
  PDFRadioGroup,
  type PDFRef,
  PDFSignature,
  PDFTextField,
  type PDFDocument,
  type PDFField,
} from "@cantoo/pdf-lib";
import { ToolError, invalid } from "../errors";
import { encryptionNote, openPdf, savePdf } from "../pdf/open";
import { csvCell, file, named, textFile } from "../util/files";
import type { InputFile, ToolRun } from "../types";

/* ------------------------------------------------------------- metadata */

interface MetadataSnapshot {
  title: string;
  author: string;
  subject: string;
  creator: string;
  producer: string;
  keywords: string;
  created: string | null;
  modified: string | null;
  pages: number;
  encrypted: boolean;
  version: string;
}

function readMetadata(doc: PDFDocument, bytes: Uint8Array): MetadataSnapshot {
  const date = (d: Date | undefined) => (d && !Number.isNaN(d.getTime()) ? d.toISOString() : null);
  const head = new TextDecoder("latin1").decode(bytes.subarray(0, 16));
  return {
    title: doc.getTitle() ?? "",
    author: doc.getAuthor() ?? "",
    subject: doc.getSubject() ?? "",
    creator: doc.getCreator() ?? "",
    producer: doc.getProducer() ?? "",
    keywords: doc.getKeywords() ?? "",
    created: date(doc.getCreationDate()),
    modified: date(doc.getModificationDate()),
    pages: doc.getPageCount(),
    encrypted: encryptionNote(doc).length > 0,
    version: /%PDF-(\d\.\d)/.exec(head)?.[1] ?? "?",
  };
}

export async function inspectMetadata(f: InputFile, password?: string) {
  const doc = await openPdf(f, password);
  return readMetadata(doc, f.bytes);
}

const FIELDS = ["title", "author", "subject", "creator", "keywords"] as const;

export const metadata: ToolRun = async ([f], options) => {
  const doc = await openPdf(f!, options.password);
  const before = readMetadata(doc, f!.bytes);
  if (options.strip) {
    const info = doc.context.lookup(doc.context.trailerInfo.Info);
    if (info) doc.context.delete(doc.context.trailerInfo.Info as PDFRef);
    doc.context.trailerInfo.Info = doc.context.register(doc.context.obj({}));
    doc.catalog.delete(PDFName.of("Metadata"));
    const bytes = await doc.save({ useObjectStreams: true, updateFieldAppearances: false });
    return {
      files: [file(named(f!.name, "clean", "pdf"), bytes, "pdf")],
      report: [{ label: "Metadata", value: "Removed every Info field and the XMP packet", tone: "good" }, ...encryptionNote(doc)],
    };
  }
  const value = (k: (typeof FIELDS)[number]) => String(options[k] ?? "").trim();
  // An option left out keeps what the file has; an empty one clears it.
  const given = (k: (typeof FIELDS)[number]) => options[k] !== undefined;
  if (given("title")) doc.setTitle(value("title"), { showInWindowTitleBar: Boolean(value("title")) });
  if (given("author")) doc.setAuthor(value("author"));
  if (given("subject")) doc.setSubject(value("subject"));
  if (given("creator")) doc.setCreator(value("creator"));
  if (given("keywords")) {
    doc.setKeywords(
      value("keywords")
        .split(",")
        .map((k) => k.trim())
        .filter(Boolean),
    );
  }
  // An old XMP packet would contradict the new Info values in some viewers.
  doc.catalog.delete(PDFName.of("Metadata"));
  const bytes = await savePdf(doc);
  const after = readMetadata(doc, bytes);
  const changes = FIELDS.filter((k) => before[k] !== after[k]).map((k) => ({
    label: k[0]!.toUpperCase() + k.slice(1),
    value: `${before[k] || "—"} → ${after[k] || "—"}`,
  }));
  return {
    files: [file(named(f!.name, "metadata", "pdf"), bytes, "pdf")],
    report: changes.length ? [...changes, ...encryptionNote(doc)] : [{ label: "Changes", value: "None — values were already the same" }],
    data: { before, after },
  };
};

/* ------------------------------------------------------------- security */

const PERMISSIONS = ["printing", "copying", "modifying", "annotating", "fillingForms", "documentAssembly", "contentAccessibility"] as const;

function strongPassword(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(24));
  return btoa(String.fromCharCode(...bytes)).replace(/[+/=]/g, "").slice(0, 28);
}

export const protect: ToolRun = async ([f], options) => {
  const userPassword = String(options.userPassword ?? "");
  if (userPassword.length < 4) throw invalid("Use an open password with at least 4 characters.");
  const ownerPassword = String(options.ownerPassword ?? "") || strongPassword();
  if (ownerPassword === userPassword) throw invalid("The owner password must differ from the open password.");
  const allowed = new Set(Array.isArray(options.permissions) ? (options.permissions as string[]) : []);
  const doc = await openPdf(f!, options.password);
  const permissions = Object.fromEntries(
    PERMISSIONS.map((p) => [p, p === "printing" ? (allowed.has(p) ? "highResolution" : false) : allowed.has(p)]),
  );
  doc.encrypt({ userPassword, ownerPassword, permissions, algorithm: "AES-256" } as Parameters<PDFDocument["encrypt"]>[0]);
  const bytes = await savePdf(doc);
  return {
    files: [file(named(f!.name, "protected", "pdf"), bytes, "pdf")],
    report: [
      { label: "Encryption", value: "AES-256 (PDF 2.0, revision 6)", tone: "good" },
      { label: "Readers may", value: [...allowed].map((p) => p.replace(/([A-Z])/g, " $1").toLowerCase()).join(", ") || "only view" },
      ...(options.ownerPassword ? [] : [{ label: "Owner password", value: "Generated and discarded — permissions cannot be lifted later" }]),
    ],
  };
};

export const unlock: ToolRun = async ([f], options) => {
  const doc = await openPdf(f!, options.password);
  if (!encryptionNote(doc).length) {
    throw new ToolError("invalid_input", "This PDF is not encrypted, so there is nothing to unlock.");
  }
  return {
    files: [file(named(f!.name, "unlocked", "pdf"), await savePdf(doc), "pdf")],
    report: [{ label: "Encryption", value: "Removed", tone: "good" }],
  };
};

/* ---------------------------------------------------------------- forms */

interface FormFieldInfo {
  name: string;
  type: "text" | "checkbox" | "radio" | "dropdown" | "list" | "signature" | "button";
  value: string | boolean | string[] | null;
  options?: string[];
  multiline?: boolean;
  readOnly: boolean;
  required: boolean;
  pages: number[];
  maxLength?: number;
}

/** Maps each widget annotation dictionary to its 1-based page number. */
function widgetPages(doc: PDFDocument): Map<PDFDict, number> {
  const map = new Map<PDFDict, number>();
  doc.getPages().forEach((p, i) => {
    const annots = p.node.Annots();
    if (!annots) return;
    for (let k = 0; k < annots.size(); k++) {
      const d = doc.context.lookup(annots.get(k));
      if (d instanceof PDFDict) map.set(d, i + 1);
    }
  });
  return map;
}

function fieldPages(map: Map<PDFDict, number>, field: PDFField): number[] {
  const out = new Set<number>();
  for (const w of field.acroField.getWidgets()) {
    const page = map.get(w.dict);
    if (page) out.add(page);
  }
  return [...out].sort((a, b) => a - b);
}

function readForm(doc: PDFDocument): FormFieldInfo[] {
  const form = doc.getForm();
  const pages = widgetPages(doc);
  return form.getFields().map((field) => {
    const base = { name: field.getName(), readOnly: field.isReadOnly(), required: field.isRequired(), pages: fieldPages(pages, field) };
    if (field instanceof PDFTextField) {
      return { ...base, type: "text", value: field.getText() ?? "", multiline: field.isMultiline(), maxLength: field.getMaxLength() };
    }
    if (field instanceof PDFCheckBox) return { ...base, type: "checkbox", value: field.isChecked() };
    if (field instanceof PDFRadioGroup) return { ...base, type: "radio", value: field.getSelected() ?? null, options: field.getOptions() };
    if (field instanceof PDFDropdown) return { ...base, type: "dropdown", value: field.getSelected()[0] ?? null, options: field.getOptions() };
    if (field instanceof PDFOptionList) return { ...base, type: "list", value: field.getSelected(), options: field.getOptions() };
    if (field instanceof PDFSignature) return { ...base, type: "signature", value: null };
    return { ...base, type: "button", value: null };
  });
}

export async function inspectForm(f: InputFile, password?: string) {
  const doc = await openPdf(f, password);
  return readForm(doc);
}

export const fillForm: ToolRun = async ([f], options) => {
  const doc = await openPdf(f!, options.password);
  const form = doc.getForm();
  const values = (options.values ?? {}) as Record<string, unknown>;
  let changed = 0;
  const readOnly: string[] = [];
  const choose = (name: string, options: string[], picked: string[]) => {
    const wrong = picked.find((v) => !options.includes(v));
    if (wrong !== undefined) throw invalid(`“${wrong}” isn't a choice for “${name}”. Use one of: ${options.join(", ")}.`);
  };
  for (const [name, value] of Object.entries(values)) {
    const field = form.getFieldMaybe(name);
    if (!field) {
      const names = form.getFields().map((x) => x.getName());
      throw names.length ? invalid(`This form has no field “${name}”. It has: ${names.slice(0, 40).join(", ")}${names.length > 40 ? " and more" : ""}.`) : new ToolError("empty", "This PDF has no form fields.");
    }
    if (field.isReadOnly()) {
      readOnly.push(name);
      continue;
    }
    if (field instanceof PDFRadioGroup || field instanceof PDFDropdown) choose(name, field.getOptions(), value ? [String(value)] : []);
    if (field instanceof PDFTextField) {
      const text = String(value ?? "");
      const max = field.getMaxLength();
      field.setText(max !== undefined ? text.slice(0, max) : text);
    } else if (field instanceof PDFCheckBox) {
      if (value) field.check();
      else field.uncheck();
    } else if (field instanceof PDFRadioGroup) {
      if (value) field.select(String(value));
      else field.clear();
    } else if (field instanceof PDFDropdown) {
      if (value) field.select(String(value));
      else field.clear();
    } else if (field instanceof PDFOptionList) {
      const list = (Array.isArray(value) ? value : [value]).filter(Boolean).map(String);
      choose(name, field.getOptions(), list);
      if (list.length) field.select(list);
      else field.clear();
    } else continue;
    changed++;
  }
  // Regenerate appearances so every viewer shows the values; fall back to
  // NeedAppearances for fields whose fonts cannot be embedded.
  try {
    form.updateFieldAppearances();
  } catch {
    form.acroForm.dict.set(PDFName.of("NeedAppearances"), doc.context.obj(true));
  }
  if (options.flatten) form.flatten();
  return {
    files: [file(named(f!.name, "filled", "pdf"), await savePdf(doc), "pdf")],
    report: [
      { label: "Fields filled", value: String(changed) },
      ...(readOnly.length ? [{ label: "Read-only, left as they were", value: readOnly.join(", "), tone: "warn" as const }] : []),
      ...(options.flatten ? [{ label: "Form", value: "Flattened — values are now part of the page" }] : []),
      ...encryptionNote(doc),
    ],
  };
};

export const exportForm: ToolRun = async ([f], options) => {
  const doc = await openPdf(f!, options.password);
  const fields = readForm(doc);
  if (!fields.length) throw new ToolError("empty", "This PDF has no form fields.");
  if (options.format === "csv") {
    const csv = ["name,type,value,pages,required", ...fields.map((x) => [x.name, x.type, x.value, x.pages.join(" "), x.required].map(csvCell).join(","))].join("\n");
    return { files: [textFile(named(f!.name, "form-data", "csv"), csv, "csv")], report: [{ label: "Fields", value: String(fields.length) }] };
  }
  const json = { document: f!.name, exportedAt: new Date().toISOString(), fields };
  return {
    files: [textFile(named(f!.name, "form-data", "json"), JSON.stringify(json, null, 2), "json")],
    report: [{ label: "Fields", value: String(fields.length) }],
    data: json,
  };
};

