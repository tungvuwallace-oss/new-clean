// BIZZTALK — built-in OCR on macOS (Apple Vision), run with:
//   osascript -l JavaScript vision.js <file> image|pdf
// Prints JSON {"vi": bool, "pages": ["text", ...], "error": string|null}.
// Nothing leaves the computer; Vision runs on-device.
ObjC.import("Foundation");
ObjC.import("AppKit");
ObjC.import("Vision");
ObjC.import("Quartz");

const MAX_PAGES = 20;
const WANT = ["vi-VT", "en-US"];

function languages(req) {
  try {
    const sup = ObjC.deepUnwrap(req.supportedRecognitionLanguagesAndReturnError(null)) || [];
    const ok = WANT.filter((l) => sup.indexOf(l) >= 0);
    return { list: ok.length ? ok : ["en-US"], vi: ok.indexOf("vi-VT") >= 0 };
  } catch (e) {
    return { list: ["en-US"], vi: false };
  }
}

// Lines in reading order; a blank line where the vertical gap is large, so
// paragraphs survive (the app splits text into blocks on blank lines).
function recognise(handler, state) {
  const req = $.VNRecognizeTextRequest.alloc.init;
  req.recognitionLevel = 0; // accurate
  req.usesLanguageCorrection = true;
  const lang = languages(req);
  state.vi = lang.vi;
  req.recognitionLanguages = $(lang.list);
  const err = Ref();
  if (!handler.performRequestsError($([req]), err)) return "";
  const res = req.results;
  const n = res ? res.count : 0;
  const lines = [];
  for (let i = 0; i < n; i++) {
    const obs = res.objectAtIndex(i);
    const cand = obs.topCandidates(1);
    if (!cand || cand.count === 0) continue;
    const b = obs.boundingBox;
    lines.push({ text: cand.objectAtIndex(0).string.js, top: b.origin.y + b.size.height, h: b.size.height });
  }
  lines.sort((a, b) => b.top - a.top);
  let out = "";
  let prev = null;
  for (const l of lines) {
    if (prev && prev.top - prev.h - l.top > Math.max(prev.h, l.h) * 1.2) out += "\n";
    out += l.text + "\n";
    prev = l;
  }
  return out.trim();
}

function run(argv) {
  const path = argv[0];
  const mode = argv[1] || "image";
  const state = { vi: false };
  const pages = [];
  try {
    const url = $.NSURL.fileURLWithPath(path);
    if (mode === "pdf") {
      const doc = $.PDFDocument.alloc.initWithURL(url);
      if (!doc || doc.isNil()) return JSON.stringify({ vi: false, pages: [], error: "open" });
      const count = Math.min(doc.pageCount, MAX_PAGES);
      for (let i = 0; i < count; i++) {
        const page = doc.pageAtIndex(i);
        const box = page.boundsForBox(0);
        const scale = Math.min(3, 2400 / Math.max(box.size.width, box.size.height, 1));
        const img = page.thumbnailOfSizeForBox($.NSMakeSize(box.size.width * scale, box.size.height * scale), 0);
        const cg = img.CGImageForProposedRectContextHints(null, null, null);
        const handler = $.VNImageRequestHandler.alloc.initWithCGImageOptions(cg, $({}));
        pages.push(recognise(handler, state));
      }
    } else {
      const handler = $.VNImageRequestHandler.alloc.initWithURLOptions(url, $({}));
      pages.push(recognise(handler, state));
    }
    return JSON.stringify({ vi: state.vi, pages: pages, error: null });
  } catch (e) {
    return JSON.stringify({ vi: state.vi, pages: pages, error: String(e) });
  }
}
