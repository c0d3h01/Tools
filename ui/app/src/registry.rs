//! Every tool on the site. Pages, search, navigation and the sitemap come from
//! this list, so adding a tool is one entry here plus its code.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Organize,
    Edit,
    Convert,
    Images,
    Optimize,
    Security,
    Files,
}

/// Where a tool does its work, shown on every tool page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runs {
    Device,
    Server,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Tool {
    pub id: &'static str,
    pub name: &'static str,
    pub line: &'static str,
    pub category: Category,
    pub keywords: &'static str,
    pub runs: Runs,
}

impl Runs {
    pub fn label(self) -> &'static str {
        match self {
            Runs::Device => "Runs on your device",
            Runs::Server => "Uses our server",
        }
    }
}

impl Category {
    pub const ALL: [Category; 7] = [
        Category::Organize,
        Category::Edit,
        Category::Convert,
        Category::Images,
        Category::Optimize,
        Category::Security,
        Category::Files,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Category::Organize => "organize",
            Category::Edit => "edit",
            Category::Convert => "convert",
            Category::Images => "images",
            Category::Optimize => "optimize",
            Category::Security => "security",
            Category::Files => "files",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Category::Organize => "Organize",
            Category::Edit => "Edit",
            Category::Convert => "Convert",
            Category::Images => "Images",
            Category::Optimize => "Optimize",
            Category::Security => "Secure",
            Category::Files => "Files & data",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Category::Organize => "Combine, split, reorder and turn pages.",
            Category::Edit => "Number, stamp, fill forms and set details.",
            Category::Convert => "Move between PDF, Office, images and the web.",
            Category::Images => "Shrink, resize, crop, turn and clean pictures.",
            Category::Optimize => "Smaller files, repaired files, searchable scans.",
            Category::Security => "Lock, unlock, black out and compare.",
            Category::Files => "Checksums, ZIP, Base64, JSON, CSV and QR codes.",
        }
    }

    pub fn tools(self) -> impl Iterator<Item = &'static Tool> {
        TOOLS.iter().filter(move |t| t.category == self)
    }
}

pub fn tool(id: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.id == id)
}

const fn t(id: &'static str, category: Category, runs: Runs, name: &'static str, line: &'static str, keywords: &'static str) -> Tool {
    Tool {
        id,
        name,
        line,
        category,
        keywords,
        runs,
    }
}

use Category::*;
use Runs::*;

#[rustfmt::skip]
pub static TOOLS: [Tool; 50] = [
    t("merge", Organize, Device, "Merge PDF", "Combine documents without losing a page.", "combine join append concatenate join"),
    t("split", Organize, Device, "Split PDF", "One document in, exactly the parts you need out.", "separate divide extract chunks ranges"),
    t("remove-pages", Organize, Device, "Remove pages", "Delete the pages you don't need.", "delete drop pages trim"),
    t("extract-pages", Organize, Device, "Extract pages", "Save chosen pages as a new PDF.", "pull select subset copy pages"),
    t("rotate", Organize, Device, "Rotate PDF", "Turn sideways scans the right way up.", "turn orientation landscape portrait sideways"),
    t("crop", Organize, Device, "Crop PDF", "Trim margins, keep the content.", "trim margins cut white space"),
    t("n-up", Organize, Device, "N-up PDF", "Print 2 to 16 pages on each sheet.", "impose multiple pages handout 2-up 4-up print"),
    t("booklet", Organize, Device, "PDF Booklet", "Print-ready folded booklets.", "impose zine fold saddle stitch print"),
    t("compress", Optimize, Device, "Compress PDF", "Make a PDF smaller so it is easier to send.", "shrink reduce size optimize email smaller size mb"),
    t("repair", Optimize, Device, "Repair PDF", "Rescue a file that will not open.", "fix corrupt damaged recover broken"),
    t("ocr", Optimize, Device, "OCR PDF", "Turn scans into searchable text.", "scan searchable text layer recognize ocr image to text read"),
    t("pdfa", Optimize, Device, "PDF to PDF/A", "Save a PDF for long-term storage.", "archive long term compliance iso preservation"),
    t("flatten", Optimize, Device, "Flatten PDF", "Make form answers and notes permanent.", "rasterize freeze annotations forms print"),
    t("jpg-to-pdf", Convert, Device, "Image to PDF", "Photos and scans into one document.", "jpg jpeg png photo picture image heic photo to pdf picture to pdf"),
    t("scan-to-pdf", Convert, Device, "Scan to PDF", "Clean up phone photos of paper.", "camera phone document scanner photo grayscale"),
    t("word-to-pdf", Convert, Device, "Word to PDF", "Turn a Word document into a PDF.", "docx word office document"),
    t("powerpoint-to-pdf", Convert, Device, "PowerPoint to PDF", "One PDF page per slide.", "pptx slides presentation office deck"),
    t("excel-to-pdf", Convert, Device, "Excel to PDF", "Turn a spreadsheet into a PDF.", "xlsx csv spreadsheet office table"),
    t("html-to-pdf", Convert, Server, "HTML to PDF", "Save a web page as a PDF.", "url website webpage chrome html"),
    t("pdf-to-jpg", Convert, Device, "PDF to image", "Every page as a sharp image.", "jpg jpeg png webp image export render"),
    t("pdf-to-word", Convert, Device, "PDF to Word", "An editable DOCX from any PDF.", "docx word editable convert text"),
    t("pdf-to-powerpoint", Convert, Device, "PDF to PowerPoint", "Pages become a slide deck.", "pptx powerpoint slides presentation deck"),
    t("pdf-to-excel", Convert, Device, "PDF to Excel", "Turn PDF tables into a spreadsheet.", "xlsx excel spreadsheet table data csv"),
    t("pdf-to-text", Convert, Device, "PDF to text", "Just the words, in order.", "txt plain text extract copy content"),
    t("pdf-to-markdown", Convert, Device, "PDF to Markdown", "Content ready for docs and wikis.", "md markdown docs wiki notes"),
    t("extract-images", Convert, Device, "Extract images", "Recover the pictures inside a PDF.", "photos pictures embedded media export"),
    t("page-numbers", Edit, Device, "Page numbers", "Add a number to every page.", "pagination numbering footer header pages"),
    t("watermark", Edit, Device, "Watermark", "Stamp text or an image on every page.", "stamp draft confidential logo brand"),
    t("metadata", Edit, Device, "Edit metadata", "Change or remove the title, author and keywords.", "properties title author keywords info privacy"),
    t("protect", Security, Device, "Protect PDF", "Add a password and choose what readers can do.", "password encrypt lock permissions secure aes"),
    t("unlock", Security, Device, "Unlock PDF", "Remove encryption from a file you own.", "decrypt password remove protection open"),
    t("redact", Security, Device, "Redact PDF", "Remove the words, not just cover them.", "black out censor hide sensitive gdpr pii hide text"),
    t("compare", Security, Device, "Compare PDF", "See exactly what changed.", "diff changes versions revision side by side"),
    t("fill-form", Edit, Device, "Fill PDF form", "Type into a PDF form and save it.", "acroform fields checkbox application input"),
    t("export-form", Edit, Device, "Export form data", "Save the answers from a PDF form as a file.", "json csv fields data extract archive"),
    t("compress-image", Images, Device, "Compress image", "Smaller photos that still look right.", "reduce shrink smaller optimize jpg png webp kb photo upload limit"),
    t("resize-image", Images, Device, "Resize image", "Exact pixel sizes in one step.", "scale dimensions pixels width height passport smaller bigger"),
    t("convert-image", Images, Device, "Convert image", "JPG, PNG and WebP, any direction.", "jpg to png png to jpg webp to jpg heic tiff bmp format change"),
    t("crop-image", Images, Device, "Crop image", "Drag a frame, pick a shape or trim borders.", "square aspect ratio trim border instagram profile cut"),
    t("rotate-image", Images, Device, "Rotate image", "Turn or mirror photos.", "turn flip mirror sideways upside down"),
    t("clean-image", Images, Device, "Remove photo data", "Remove location and camera details.", "exif metadata gps location privacy strip remove"),
    t("make-favicon", Images, Device, "Make favicon", "Every icon size a website needs, from one picture.", "favicon ico website icon apple touch icon pwa manifest logo app icon"),
    t("hash-file", Files, Device, "Hash a file", "Check that a download is complete and unchanged.", "checksum hash sha256 sha-256 sha1 md5 crc32 sha512 verify download integrity compare files identical fingerprint"),
    t("zip-files", Files, Device, "Make a ZIP", "Put many files into one ZIP.", "zip archive compress files folder bundle combine files send files"),
    t("unzip", Files, Device, "Open a ZIP", "See and save what's inside, on any device.", "unzip extract open zip decompress archive zip file"),
    t("base64", Files, Device, "Base64 encode or decode", "Files to text and back again.", "base64 encode decode data uri data url image to base64 base64 to image base64 to pdf embed"),
    t("format-json", Files, Device, "Format JSON", "Make JSON easy to read, or as small as it can be.", "json format beautify pretty print minify validate lint viewer sort keys"),
    t("csv-to-json", Files, Device, "CSV to JSON", "Turn CSV rows into JSON records.", "csv tsv json convert spreadsheet records api excel to json"),
    t("json-to-csv", Files, Device, "JSON to CSV", "API data you can open in a spreadsheet.", "json csv excel spreadsheet export convert table api"),
    t("qr-code", Files, Device, "Make a QR code", "A link or note anyone can scan.", "qr qr code barcode link url wifi scan menu generator"),
];
