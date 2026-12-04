import { parseName, initials, formatRef, inText, referenceList, missing, matrixRows, summaryMarkdown, authorYear } from "./cite.ts";
let fail = 0, n = 0;
const ok = (c, m) => { n++; if (!c) { fail++; console.log("FAIL", m); } };
const eq = (a, b, m) => ok(a === b, `${m}\n   got: ${a}\n  want: ${b}`);
const M = (o) => ({ title: "", authors: [], year: "", journal: "", volume: "", issue: "", pages: "", publisher: "", place: "", doi: "", url: "", kind: "bai_bao", lang: "vi", ...o });

// names
let p = parseName("Nguyễn Văn An");
ok(p.vn && p.family === "Nguyễn" && p.given === "Văn An", "vn name");
p = parseName("Nguyen Van An");
ok(p.vn && p.family === "Nguyen", "accent-free vn name");
p = parseName("John A. Smith");
ok(!p.vn && p.family === "Smith" && p.given === "John A.", "western name");
p = parseName("Ludwig van Beethoven");
eq(p.family, "van Beethoven", "particle");
p = parseName("Smith, John");
ok(p.family === "Smith" && p.given === "John", "comma form");
eq(initials("Văn An"), "V. A.", "initials vn");
eq(initials("Jean-Paul"), "J.-P.", "hyphen initials");

const vi = M({ title: "Ảnh hưởng của chuyển đổi số đến hiệu quả hoạt động của doanh nghiệp nhỏ và vừa", authors: ["Nguyễn Văn An", "Trần Thị Bích Ngọc"], year: "2022", journal: "Tạp chí Khoa học Đại học Mở TP.HCM", volume: "17", issue: "3", pages: "45-58", doi: "10.46223/abc.2022" });
const en = M({ title: "Digital finance and household consumption in Vietnam", authors: ["John A. Smith", "Mai Lan Pham", "Thomas Müller"], year: "2021", journal: "Journal of Asian Economics", volume: "78", pages: "101-120", doi: "10.1016/j.asieco.2021.101234", lang: "en" });
const book = M({ title: "Giáo trình Kinh tế vi mô", authors: ["Lê Thị Hà"], year: "2019", kind: "sach", publisher: "NXB Giáo dục Việt Nam", place: "Hà Nội" });

// APA 7
eq(formatRef(vi, "apa"), "Nguyễn, V. A., & Trần, T. B. N. (2022). Ảnh hưởng của chuyển đổi số đến hiệu quả hoạt động của doanh nghiệp nhỏ và vừa. *Tạp chí Khoa học Đại học Mở TP.HCM*, *17*(3), 45–58. https://doi.org/10.46223/abc.2022", "apa vi article");
eq(formatRef(en, "apa"), "Smith, J. A., Pham, M. L., & Müller, T. (2021). Digital finance and household consumption in Vietnam. *Journal of Asian Economics*, *78*, 101–120. https://doi.org/10.1016/j.asieco.2021.101234", "apa en article");
eq(formatRef(book, "apa"), "Lê, T. H. (2019). *Giáo trình Kinh tế vi mô*. NXB Giáo dục Việt Nam.", "apa book");
eq(formatRef(M({ title: "Báo cáo thường niên", year: "" }), "apa"), "Báo cáo thường niên (n.d.).", "apa no author");
// IEEE
eq(formatRef(en, "ieee", 2), "[2] J. A. Smith, M. L. Pham, and T. Müller, “Digital finance and household consumption in Vietnam,” *Journal of Asian Economics*, vol. 78, pp. 101–120, 2021. doi: 10.1016/j.asieco.2021.101234.", "ieee article");
eq(formatRef(book, "ieee", 1), "[1] T. H. Lê, *Giáo trình Kinh tế vi mô*. Hà Nội: NXB Giáo dục Việt Nam, 2019.", "ieee book");
// VN thesis style
eq(formatRef(vi, "vn", 1), "[1] Nguyễn Văn An và Trần Thị Bích Ngọc (2022), “Ảnh hưởng của chuyển đổi số đến hiệu quả hoạt động của doanh nghiệp nhỏ và vừa”, *Tạp chí Khoa học Đại học Mở TP.HCM*, 17(3), tr. 45-58. DOI: 10.46223/abc.2022.", "vn article");
eq(formatRef(book, "vn", 3), "[3] Lê Thị Hà (2019), *Giáo trình Kinh tế vi mô*, NXB Giáo dục Việt Nam, Hà Nội.", "vn book");
ok(formatRef(en, "vn", 4).startsWith("[4] Smith, J. A., Pham, M. L., and Müller, T. (2021), “Digital finance"), "vn foreign: " + formatRef(en, "vn", 4));

// in-text
eq(inText(vi, "apa"), "(Nguyễn & Trần, 2022)", "intext 2 authors");
eq(inText(en, "apa", 1, "12"), "(Smith và cộng sự, 2021, tr. 12)", "intext 3+ vi");
eq(inText(en, "apa", 1, "", false), "(Smith et al., 2021)", "intext 3+ en");
eq(inText(vi, "ieee", 5, "7"), "[5, tr. 7]", "intext numbered");
eq(authorYear(vi), "Nguyễn & Trần (2022)", "author year");

// list ordering: VN style groups Vietnamese first and sorts by given name (tên)
const an = M({ title: "B", authors: ["Phạm Minh Tuấn"], year: "2020" });
const list = referenceList([{ meta: en, key: "e" }, { meta: vi, key: "v" }, { meta: an, key: "a" }, { meta: book, key: "b" }], "vn");
eq(list.ordered.map((x) => x.key).join(","), "v,b,a,e", "vn order: An < Hà < Tuấn, foreign last");
ok(list.markdown.includes("## Tài liệu tiếng Việt") && list.markdown.includes("## Tài liệu tiếng nước ngoài") && list.markdown.includes("[4] Smith"), "groups + continuous numbering");
ok(!list.plain.includes("*") && !list.plain.includes("#"), "plain text for clipboard");
const apa = referenceList([{ meta: en, key: "e" }, { meta: vi, key: "v" }, { meta: book, key: "b" }], "apa");
eq(apa.ordered.map((x) => x.key).join(","), "b,v,e", "apa: Lê < Nguyễn < Smith");
eq(referenceList([{ meta: en, key: "e" }, { meta: vi, key: "v" }], "ieee").ordered[0].key, "e", "ieee keeps order");

eq(formatRef(M({ title: "Báo cáo kinh tế thường niên", publisher: "VCCI" }), "vn", 2), "[2] “Báo cáo kinh tế thường niên” (không rõ năm), VCCI.", "vn no author");
ok(missing(M({ title: "x" })).join(",") === "tác giả,năm,tên tạp chí", "missing fields");
const S = { problem: { text: "", source: "" }, objective: { text: "Đánh giá tác động", source: "Trang 1" }, method: { text: "Hồi quy", source: "" }, data: { text: "", source: "" }, findings: { text: "Tăng 12,5%", source: "Trang 9" }, limits: { text: "", source: "" }, contribution: { text: "", source: "" }, dropped: 0 };
const rows = matrixRows([{ meta: vi, summary: S, name: "a.pdf" }, { meta: M({}), summary: null, name: "b.pdf" }]);
ok(rows[0][1] === "Tác giả (năm)" && rows[1][1] === "Nguyễn & Trần (2022)" && rows[1][5] === "Đánh giá tác động (Trang 1)" && rows[1][4] === "Không nêu", "matrix: " + JSON.stringify(rows[1]));
ok(rows[2][2] === "b.pdf" && rows[2][5] === "", "matrix without summary");
ok(rows[1][3] === "Tạp chí Khoa học Đại học Mở TP.HCM, tập 17, số 3, tr. 45-58", "venue: " + rows[1][3]);
const md = summaryMarkdown(vi, S);
ok(md.startsWith("# TÓM TẮT NGHIÊN CỨU") && md.includes("## Kết quả chính\nTăng 12,5% (Trang 9)") && md.includes("## Hạn chế\nBài không nêu rõ."), "summary md");

console.log(fail ? `${fail}/${n} FAIL` : `${n}/${n} pass`);
process.exit(fail ? 1 : 0);
