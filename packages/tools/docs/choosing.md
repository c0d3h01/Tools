# Choosing a tool

50 tools for PDFs, pictures and files. All of them run on the machine or in the browser that calls them, and none sends a file anywhere. Inputs are never changed: every result is a new file.

Find the job below, open that tool's guide for its options, then run it. Don't guess an option: an unknown one is refused, and the message lists the ones that exist.

## Common jobs

| Job | How |
| --- | --- |
| Read a PDF with a language model | `pdf-to-markdown`. If it reports no text, the PDF is a scan: run `ocr`, then `pdf-to-markdown` on the result. |
| Turn photos of paper into a searchable PDF | `scan-to-pdf`, then `ocr`. |
| Read the text in a picture | `jpg-to-pdf`, then `ocr` with `alsoText`. |
| Fill in a form | `export-form` for the field names, then `fill-form`, with `flatten` if nobody should edit it afterwards. |
| Share a document without private details | `redact`, look at the result, then `metadata` with `strip`. |
| Get a PDF under a size limit | `compress` with `balanced`, then `high`, then `extreme` on the original until it fits. |
| Get a picture under a size limit | `compress-image` with `targetKB`. |
| Reorder pages | `extract-pages` with the pages in the new order. |
| Work on a locked PDF | Pass `password` to any PDF tool. The result isn't encrypted: use `protect` to lock it again. |

## Organize

| Tool | Use it to | Limits |
| --- | --- | --- |
| [`merge`](tools/merge.md) | Join 2 to 50 PDFs into one, in the order given, with a bookmark for each source. | It takes PDFs only. Turn pictures into a PDF with `jpg-to-pdf` first. |
| [`split`](tools/split.md) | Cut one PDF into several files: by page ranges, every page, every N pages, or top-level bookmarks. | To get a single PDF with chosen pages, use `extract-pages`. |
| [`remove-pages`](tools/remove-pages.md) | Delete the listed pages and keep the rest in order. | To name the pages to keep instead, use `extract-pages`. |
| [`extract-pages`](tools/extract-pages.md) | Make one PDF from the listed pages, in the order listed. This is also how to reorder pages. | For one file per range, use `split`. |
| [`rotate`](tools/rotate.md) | Turn all or some pages of a PDF by 90, 180 or 270 degrees clockwise. Lossless. | For picture files, use `rotate-image`. |
| [`crop`](tools/crop.md) | Trim the edges of PDF pages by a percentage of the page size. | Cropped content is hidden, not deleted. To remove private content, use `redact`. For picture files, use `crop-image`. |
| [`n-up`](tools/n-up.md) | Put 2, 4, 6, 9 or 16 pages on each sheet, for handouts or saving paper. | For a folded booklet, use `booklet`. |
| [`booklet`](tools/booklet.md) | Reorder pages, two on each side of a sheet, so a double-sided print folds into a booklet. |  |

## Edit

| Tool | Use it to | Limits |
| --- | --- | --- |
| [`page-numbers`](tools/page-numbers.md) | Write page numbers on a PDF, with a choice of format, position, font and first number. |  |
| [`watermark`](tools/watermark.md) | Stamp text or a picture on PDF pages, once or tiled. Also useful for placing a logo. | A watermark can be removed by someone with PDF software. It doesn't protect or hide anything. |
| [`metadata`](tools/metadata.md) | Set a PDF's title, author, subject, creator and keywords, or clear them all with `strip`. Anything left out stays as it is. | It doesn't touch what is written on the pages. |
| [`fill-form`](tools/fill-form.md) | Fill the fields of a PDF form by name. | Run `export-form` first to get the exact field names and choices. It can't fill a form that is only drawn on the page. |
| [`export-form`](tools/export-form.md) | List a PDF form's fields with their type, page and current value, as JSON or CSV. |  |

## Convert

| Tool | Use it to | Limits |
| --- | --- | --- |
| [`jpg-to-pdf`](tools/jpg-to-pdf.md) | Put pictures (JPG, PNG, WebP, GIF, TIFF, BMP, AVIF) into one PDF, one per page, in the order given. | For photos of paper that need cleaning up, use `scan-to-pdf`. |
| [`scan-to-pdf`](tools/scan-to-pdf.md) | Turn photos of paper into a clean PDF: greyscale, more contrast and a white background. | It doesn't read the text: run `ocr` on the result. To keep pictures as they are, use `jpg-to-pdf`. |
| [`word-to-pdf`](tools/word-to-pdf.md) | Convert a .docx file to a PDF with selectable text. | It typesets the document again, so floating shapes and text boxes are simplified. It can't read .doc, .rtf or .odt. |
| [`powerpoint-to-pdf`](tools/powerpoint-to-pdf.md) | Convert a .pptx file to a PDF with one page per slide. | Charts, SmartArt and effects are simplified. It can't read .ppt. |
| [`excel-to-pdf`](tools/excel-to-pdf.md) | Lay out an .xlsx or .csv file as PDF tables, with a section for each sheet. | It prints cell values, not charts. It can't read .xls. |
| [`html-to-pdf`](tools/html-to-pdf.md) | Convert an HTML file to a PDF: headings, text, lists, tables and embedded pictures. | It doesn't run a browser: CSS layout, scripts, web fonts and linked pictures are ignored, and it can't open a web address. |
| [`pdf-to-jpg`](tools/pdf-to-jpg.md) | Draw PDF pages as JPG, PNG or WebP pictures, one per page. | To get the original pictures inside a PDF, use `extract-images`. |
| [`pdf-to-word`](tools/pdf-to-word.md) | Rebuild a PDF's text as an editable .docx, with headings, paragraphs, bold and italics. | Exact layout isn't kept. A scanned PDF has no text: run `ocr` first. |
| [`pdf-to-powerpoint`](tools/pdf-to-powerpoint.md) | Make a .pptx with each page as a full-slide picture and its text in the speaker notes. | The slides are pictures, so their text can't be edited. For editable text, use `pdf-to-word`. |
| [`pdf-to-excel`](tools/pdf-to-excel.md) | Pull the tables in a PDF into an .xlsx (a sheet per page) or .csv file. | Columns are worked out from how text lines up, so check the result. A scanned PDF needs `ocr` first. |
| [`pdf-to-text`](tools/pdf-to-text.md) | Get a PDF's text in reading order. The usual choice for searching, summarising or indexing. | To keep headings and lists, use `pdf-to-markdown`. A scanned PDF needs `ocr` first. |
| [`pdf-to-markdown`](tools/pdf-to-markdown.md) | Get a PDF's text as Markdown with headings and lists. The best choice when a language model will read it. | Tables come out as plain text: use `pdf-to-excel` for those. A scanned PDF needs `ocr` first. |
| [`extract-images`](tools/extract-images.md) | Save the pictures embedded in a PDF at their original resolution. | To turn whole pages into pictures, use `pdf-to-jpg`. |

## Images

| Tool | Use it to | Limits |
| --- | --- | --- |
| [`compress-image`](tools/compress-image.md) | Make pictures smaller by quality, largest side or a target size in KB. Location and camera details are dropped too. | To set an exact width or height, use `resize-image`. |
| [`resize-image`](tools/resize-image.md) | Change the size of pictures by percentage or to exact pixels. | To cut part of a picture away, use `crop-image`. |
| [`convert-image`](tools/convert-image.md) | Convert pictures (JPG, PNG, WebP, GIF, BMP, TIFF, AVIF) to JPG, PNG or WebP. | Animated GIFs keep only one frame. It can't read HEIC or SVG. To put pictures in a PDF, use `jpg-to-pdf`. |
| [`crop-image`](tools/crop-image.md) | Cut pictures to a shape such as 1:1 or 16:9 (`ratio`), trim a plain border (`trim`), or cut to exact pixels (`area`). | To change the size without cutting anything off, use `resize-image`. |
| [`rotate-image`](tools/rotate-image.md) | Turn pictures by 90, 180 or 270 degrees clockwise, or mirror them. | For PDF pages, use `rotate`. |
| [`clean-image`](tools/clean-image.md) | Remove location, camera details and dates from pictures without changing how they look. | It doesn't hide anything visible in the picture. |
| [`make-favicon`](tools/make-favicon.md) | Make a website's icon files from one picture: favicon.ico, PNG icons, a web manifest and the HTML tags. | Start from a square picture of at least 512 pixels. |

## Optimize

| Tool | Use it to | Limits |
| --- | --- | --- |
| [`compress`](tools/compress.md) | Make a PDF smaller by recompressing and downsampling its pictures. Text and line art stay sharp. | A PDF that is mostly text shrinks little. For picture files, use `compress-image`. |
| [`repair`](tools/repair.md) | Rebuild a PDF that is damaged or won't open. | It can't bring back content that is missing from the file. |
| [`ocr`](tools/ocr.md) | Read the text in a scanned PDF and add an invisible, searchable text layer. Set `alsoText` to get a .txt file too. | It is slow, at seconds per page. If the PDF already has selectable text, use `pdf-to-text`. It takes PDFs only: turn a picture into one with `jpg-to-pdf` first. |
| [`pdfa`](tools/pdfa.md) | Convert a PDF towards PDF/A for long-term archiving. `rasterize` always gives a self-contained file, but its pages become pictures. | Check the result with a PDF/A validator where conformance is a legal requirement. |
| [`flatten`](tools/flatten.md) | Bake form fields and annotations into the page so they can't be edited. `raster` mode turns every page into a picture. | `raster` mode makes text unsearchable. To hide private content, use `redact`. |

## Secure

| Tool | Use it to | Limits |
| --- | --- | --- |
| [`protect`](tools/protect.md) | Encrypt a PDF with a password (AES-256) and choose what readers may do. | Permissions such as no printing depend on the reader's software. Only the open password keeps people out. |
| [`unlock`](tools/unlock.md) | Remove the encryption from a PDF whose password you have, or one that opens without a password but limits what readers may do. | It can't recover or guess a password. |
| [`redact`](tools/redact.md) | Permanently remove words, patterns (emails, phone, card and IBAN numbers) or areas from a PDF. Pages with a match become pictures, so nothing is left underneath. | Always check the result: words inside scanned pages aren't found unless `ocr` ran first, and patterns can miss unusual formats. |
| [`compare`](tools/compare.md) | Compare two versions of a PDF, older first: changed pixels are highlighted and added or removed words listed. |  |

## Files & data

| Tool | Use it to | Limits |
| --- | --- | --- |
| [`hash-file`](tools/hash-file.md) | Work out SHA-256, SHA-1, SHA-512, SHA-384, MD5 or CRC32 checksums, compare one with an expected value, or check whether files are identical. | MD5, SHA-1 and CRC32 catch accidents, not tampering. |
| [`zip-files`](tools/zip-files.md) | Put files into one ZIP archive. | It can't add a password. Folders aren't kept. |
| [`unzip`](tools/unzip.md) | Get the files out of a ZIP archive. | Folders are flattened. It can't open password-protected archives, or .rar and .7z. |
| [`base64`](tools/base64.md) | Turn a file or text into Base64, or Base64 back into the original file. |  |
| [`format-json`](tools/format-json.md) | Check that JSON is valid, find where it breaks, and indent or minify it. |  |
| [`csv-to-json`](tools/csv-to-json.md) | Turn CSV or TSV into a JSON array of records. | It doesn't read .xlsx. |
| [`json-to-csv`](tools/json-to-csv.md) | Turn a JSON array of records into CSV. Nested fields become columns such as `address.city`. |  |
| [`qr-code`](tools/qr-code.md) | Make a QR code as PNG and SVG from a link or any text. | It makes codes; it doesn't read them. |

## When a tool fails

Errors carry a `code` and a sentence that says what to do next.

| Code | What to do |
| --- | --- |
| `password_required`, `password_wrong` | Ask for the password and pass it as `password`. |
| `invalid_input` | Fix the option or file that the message names. |
| `not_pdf`, `damaged` | Try `repair`, or get the file again. |
| `empty` | The file has nothing to work on, such as no text or no form. |
| `unsupported` | The format isn't supported, or an optional package is missing. The message says which. |
| `too_large` | Use fewer pages, a lower resolution or a smaller file. |
| `cancelled` | The caller stopped it. |
