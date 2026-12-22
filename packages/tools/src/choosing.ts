/*
 * What each tool is for, written for a program or an AI agent that has to
 * pick one: `use` says what it does and when it fits, `avoid` says what it
 * can't do and which tool to use then. Used in the guides, the JSON Schemas
 * and the MCP server. Every tool in the catalog needs an entry.
 */
export interface Choice {
  use: string;
  avoid?: string;
  /** Other words people use for the job, for search. */
  also?: string;
}

export const CHOOSING: Record<string, Choice> = {
  /* organize */
  merge: { use: "Join 2 to 50 PDFs into one, in the order given, with a bookmark for each source.", avoid: "It takes PDFs only. Turn pictures into a PDF with `jpg-to-pdf` first." },
  split: { use: "Cut one PDF into several files: by page ranges, every page, every N pages, or top-level bookmarks.", avoid: "To get a single PDF with chosen pages, use `extract-pages`." },
  "remove-pages": { use: "Delete the listed pages and keep the rest in order.", avoid: "To name the pages to keep instead, use `extract-pages`.", also: "delete page" },
  "extract-pages": { use: "Make one PDF from the listed pages, in the order listed. This is also how to reorder pages.", avoid: "For one file per range, use `split`.", also: "reorder rearrange order sort move keep page" },
  rotate: { use: "Turn all or some pages of a PDF by 90, 180 or 270 degrees clockwise. Lossless.", avoid: "For picture files, use `rotate-image`." },
  crop: { use: "Trim the edges of PDF pages by a percentage of the page size.", avoid: "Cropped content is hidden, not deleted. To remove private content, use `redact`. For picture files, use `crop-image`." },
  "n-up": { use: "Put 2, 4, 6, 9 or 16 pages on each sheet, for handouts or saving paper.", avoid: "For a folded booklet, use `booklet`." },
  booklet: { use: "Reorder pages, two on each side of a sheet, so a double-sided print folds into a booklet." },

  /* optimize */
  compress: { use: "Make a PDF smaller by recompressing and downsampling its pictures. Text and line art stay sharp.", avoid: "A PDF that is mostly text shrinks little. For picture files, use `compress-image`.", also: "smaller size email reduce" },
  repair: { use: "Rebuild a PDF that is damaged or won't open.", avoid: "It can't bring back content that is missing from the file." },
  ocr: { use: "Read the text in a scanned PDF and add an invisible, searchable text layer. Set `alsoText` to get a .txt file too.", avoid: "It is slow, at seconds per page. If the PDF already has selectable text, use `pdf-to-text`. It takes PDFs only: turn a picture into one with `jpg-to-pdf` first.", also: "text image picture photo scan scanned read recognise recognize handwriting" },
  pdfa: { use: "Convert a PDF towards PDF/A for long-term archiving. `rasterize` always gives a self-contained file, but its pages become pictures.", avoid: "Check the result with a PDF/A validator where conformance is a legal requirement." },
  flatten: { use: "Bake form fields and annotations into the page so they can't be edited. `raster` mode turns every page into a picture.", avoid: "`raster` mode makes text unsearchable. To hide private content, use `redact`." },

  /* convert */
  "jpg-to-pdf": { use: "Put pictures (JPG, PNG, WebP, GIF, TIFF, BMP, AVIF) into one PDF, one per page, in the order given.", avoid: "For photos of paper that need cleaning up, use `scan-to-pdf`.", also: "photo picture combine" },
  "scan-to-pdf": { use: "Turn photos of paper into a clean PDF: greyscale, more contrast and a white background.", avoid: "It doesn't read the text: run `ocr` on the result. To keep pictures as they are, use `jpg-to-pdf`.", also: "receipt paper document" },
  "word-to-pdf": { use: "Convert a .docx file to a PDF with selectable text.", avoid: "It typesets the document again, so floating shapes and text boxes are simplified. It can't read .doc, .rtf or .odt." },
  "powerpoint-to-pdf": { use: "Convert a .pptx file to a PDF with one page per slide.", avoid: "Charts, SmartArt and effects are simplified. It can't read .ppt." },
  "excel-to-pdf": { use: "Lay out an .xlsx or .csv file as PDF tables, with a section for each sheet.", avoid: "It prints cell values, not charts. It can't read .xls." },
  "html-to-pdf": { use: "Convert an HTML file to a PDF: headings, text, lists, tables and embedded pictures.", avoid: "It doesn't run a browser: CSS layout, scripts, web fonts and linked pictures are ignored, and it can't open a web address." },
  "pdf-to-jpg": { use: "Draw PDF pages as JPG, PNG or WebP pictures, one per page.", avoid: "To get the original pictures inside a PDF, use `extract-images`.", also: "picture image photo thumbnail preview screenshot page png webp" },
  "pdf-to-word": { use: "Rebuild a PDF's text as an editable .docx, with headings, paragraphs, bold and italics.", avoid: "Exact layout isn't kept. A scanned PDF has no text: run `ocr` first." },
  "pdf-to-powerpoint": { use: "Make a .pptx with each page as a full-slide picture and its text in the speaker notes.", avoid: "The slides are pictures, so their text can't be edited. For editable text, use `pdf-to-word`." },
  "pdf-to-excel": { use: "Pull the tables in a PDF into an .xlsx (a sheet per page) or .csv file.", avoid: "Columns are worked out from how text lines up, so check the result. A scanned PDF needs `ocr` first.", also: "table tables spreadsheet csv" },
  "pdf-to-text": { use: "Get a PDF's text in reading order. The usual choice for searching, summarising or indexing.", avoid: "To keep headings and lists, use `pdf-to-markdown`. A scanned PDF needs `ocr` first.", also: "summarize summarise summary read index extract words" },
  "pdf-to-markdown": { use: "Get a PDF's text as Markdown with headings and lists. The best choice when a language model will read it.", avoid: "Tables come out as plain text: use `pdf-to-excel` for those. A scanned PDF needs `ocr` first.", also: "summarize summarise summary read llm ai language model extract text" },
  "extract-images": { use: "Save the pictures embedded in a PDF at their original resolution.", avoid: "To turn whole pages into pictures, use `pdf-to-jpg`.", also: "photo picture pictures logo" },

  /* edit */
  "page-numbers": { use: "Write page numbers on a PDF, with a choice of format, position, font and first number." },
  watermark: { use: "Stamp text or a picture on PDF pages, once or tiled. Also useful for placing a logo.", avoid: "A watermark can be removed by someone with PDF software. It doesn't protect or hide anything.", also: "logo stamp draft confidential" },
  metadata: { use: "Set a PDF's title, author, subject, creator and keywords, or clear them all with `strip`. Anything left out stays as it is.", avoid: "It doesn't touch what is written on the pages." },
  "fill-form": { use: "Fill the fields of a PDF form by name.", avoid: "Run `export-form` first to get the exact field names and choices. It can't fill a form that is only drawn on the page.", also: "complete fields" },
  "export-form": { use: "List a PDF form's fields with their type, page and current value, as JSON or CSV." },

  /* security */
  protect: { use: "Encrypt a PDF with a password (AES-256) and choose what readers may do.", avoid: "Permissions such as no printing depend on the reader's software. Only the open password keeps people out.", also: "lock encrypt password secure" },
  unlock: { use: "Remove the encryption from a PDF whose password you have, or one that opens without a password but limits what readers may do.", avoid: "It can't recover or guess a password.", also: "open locked decrypt password remove" },
  redact: { use: "Permanently remove words, patterns (emails, phone, card and IBAN numbers) or areas from a PDF. Pages with a match become pictures, so nothing is left underneath.", avoid: "Always check the result: words inside scanned pages aren't found unless `ocr` ran first, and patterns can miss unusual formats.", also: "hide black censor anonymise anonymize private personal sensitive social security ssn names" },
  compare: { use: "Compare two versions of a PDF, older first: changed pixels are highlighted and added or removed words listed.", also: "difference differences diff changes versions" },

  /* images */
  "compress-image": { use: "Make pictures smaller by quality, largest side or a target size in KB. Location and camera details are dropped too.", avoid: "To set an exact width or height, use `resize-image`.", also: "shrink smaller size photo picture kb mb email reduce" },
  "resize-image": { use: "Change the size of pictures by percentage or to exact pixels.", avoid: "To cut part of a picture away, use `crop-image`.", also: "scale smaller bigger dimensions photo picture" },
  "convert-image": { use: "Convert pictures (JPG, PNG, WebP, GIF, BMP, TIFF, AVIF) to JPG, PNG or WebP.", avoid: "Animated GIFs keep only one frame. It can't read HEIC or SVG. To put pictures in a PDF, use `jpg-to-pdf`.", also: "photo picture format" },
  "crop-image": { use: "Cut pictures to a shape such as 1:1 or 16:9 (`ratio`), trim a plain border (`trim`), or cut to exact pixels (`area`).", avoid: "To change the size without cutting anything off, use `resize-image`.", also: "cut square photo picture" },
  "rotate-image": { use: "Turn pictures by 90, 180 or 270 degrees clockwise, or mirror them.", avoid: "For PDF pages, use `rotate`.", also: "turn flip mirror photo picture" },
  "clean-image": { use: "Remove location, camera details and dates from pictures without changing how they look.", avoid: "It doesn't hide anything visible in the picture.", also: "exif gps privacy private" },
  "make-favicon": { use: "Make a website's icon files from one picture: favicon.ico, PNG icons, a web manifest and the HTML tags.", avoid: "Start from a square picture of at least 512 pixels." },

  /* files */
  "hash-file": { use: "Work out SHA-256, SHA-1, SHA-512, SHA-384, MD5 or CRC32 checksums, compare one with an expected value, or check whether files are identical.", avoid: "MD5, SHA-1 and CRC32 catch accidents, not tampering.", also: "verify identical duplicate same" },
  "zip-files": { use: "Put files into one ZIP archive.", avoid: "It can't add a password. Folders aren't kept.", also: "archive bundle combine" },
  unzip: { use: "Get the files out of a ZIP archive.", avoid: "Folders are flattened. It can't open password-protected archives, or .rar and .7z.", also: "extract open archive decompress" },
  base64: { use: "Turn a file or text into Base64, or Base64 back into the original file." },
  "format-json": { use: "Check that JSON is valid, find where it breaks, and indent or minify it.", also: "validate valid pretty beautify" },
  "csv-to-json": { use: "Turn CSV or TSV into a JSON array of records.", avoid: "It doesn't read .xlsx." },
  "json-to-csv": { use: "Turn a JSON array of records into CSV. Nested fields become columns such as `address.city`." },
  "qr-code": { use: "Make a QR code as PNG and SVG from a link or any text.", avoid: "It makes codes; it doesn't read them." },
};
