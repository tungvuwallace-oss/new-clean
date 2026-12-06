# Personal Data Layer — Phase 1 (T0 + T1 + T2 + T3 + T4)

Khung ứng dụng desktop chạy **offline, cục bộ**, phong cách macOS. Layout 3 vùng:
**Nguồn (trái, sidebar + bộ lọc) · Thanh lệnh (giữa: ô hỏi/tìm + nút chức năng) ·
Xem trước (phải, Quick Look)**, cầu Rust ↔ UI. Chỉ mục chạy **tự động** khi thêm
nguồn.

> **Định hướng đã duyệt (thay đổi so với backlog gốc):** khung giữa là "thanh
> lệnh" grounded, sẵn sàng để sau này cắm **LLM nhẹ local (qua Ollama) vào cổng
> C1** cho hỏi-đáp tổng hợp. Việc thêm LLM nới lỏng D2 (grounded-extractive →
> grounded-generative) và chạm R1 — đã được chủ dự án chấp thuận.
>
> Tiến độ định hướng mới: **Nền-1 … Nền-6 ✓ · LLM nhẹ (Ollama, cổng C1) ✓**.
> Còn lại: điền Duyệt máy/Dọn dẹp → T5/T6 (tận dụng LLM) → C4 (liên kết/graph).
>
> **LLM nhẹ (Ollama):** gõ câu hỏi → app tìm đoạn liên quan (T4, không đổi) → đưa
> các đoạn + câu hỏi cho **Ollama** (model local, vd qwen2.5:3b) với chỉ dẫn *chỉ
> trả lời từ nguồn, không bịa* → hiện **thẻ "Trả lời bằng AI"** (dán nhãn có thể
> sai) phía trên, **các đoạn trích dẫn thật vẫn nằm dưới**. Bật/tắt + chọn model ở
> **Cài đặt**; tự bật nếu phát hiện Ollama chạy. Đây là implementation của cổng C1
> (grounded-generative) — T4 grounded-extractive vẫn nguyên. Tất cả chạy localhost,
> không ra mạng ngoài.
>
> **Index 2 pha (tìm được ngay, AI ngấm sau):** thêm nguồn → **Pha A** lưu text +
> FTS (nhanh) → **tìm từ khoá & chat cơ bản dùng được liền**; **Pha B** tạo embedding
> chạy nền dần (trạng thái "đang ngấm AI X/Y…") để tìm ngữ nghĩa tốt lên theo thời
> gian. Bỏ được cảnh chờ index xong mới xài. Tìm kiếm là hybrid nên tự hạ xuống
> "chỉ từ khoá" khi embedding chưa xong, rồi mạnh dần khi ngấm đủ.
>
> **Dọn dẹp (kiểu gợi ý):** mục "Dọn dẹp" → chọn thư mục → quét → hiện **bảng gợi ý**:
> thẻ "File trùng lặp" (số bản thừa · dung lượng giải phóng được, xác nhận bằng hash)
> và thẻ "File lớn ≥50MB" (số file · tổng). Bấm "Xem & dọn" → vào chi tiết, tick →
> **chuyển vào Thùng rác** (khôi phục được, có xác nhận). Trùng lặp tự chừa lại 1 bản.
>
> **T6 — So sánh 2–4 file (grounded qua C1):** trong phiên, bấm **"So sánh file"** ở
> khung chat → tick 2–4 tài liệu → app đọc + lấy mẫu nội dung mỗi file → LLM nêu
> **điểm chung + điểm khác biệt của từng file**, có trích [tên file], hiện như một tin
> nhắn trong chat. Chỉ dùng nội dung thật, không suy diễn ngoài nguồn.
>
> **Nguồn gọn + Ghi chú + bỏ hộp trích dẫn phải:** thẻ NGUỒN dưới câu trả lời rút
> thành chip một dòng (tên + trang, kiểu NotebookLM), bấm để xem trước. Mỗi câu trả
> lời có nút **"Lưu note"** → ghi chú hiện ở **panel góc dưới phải** ("Ghi chú · N",
> xoá được), lưu theo từng phiên. Bỏ hộp "Đoạn được trích dẫn" ở cột phải (vẫn giữ
> nhảy trang PDF khi bấm nguồn).
>
> **Thư mục xổ ra xem file con:** trong "TRONG PHIÊN", bấm mũi tên/tên thư mục để
> xổ danh sách file bên trong; bấm file con để xem trước. Gợi ý câu hỏi ở khung giữa
> của phiên giờ cũng **do AI sinh** theo tên file thật của phiên (như trang chủ). Tóm
> tắt file: mẫu lấy đại diện hơn (đầu + rải + cuối) và có animation lúc chờ.
>
> **T8 — Quản lý media (audio/video):** audio/video được thêm/xem trước/quản lý như
> file nhưng **không hiểu nội dung ở lõi** (không chạy bước nặng tự động). Xem trước
> hiện rõ **"Chưa xử lý nội dung"** + giải thích. Cổng C3 cho phiên âm (nghe → chữ)
> **tồn tại nhưng rỗng** (`MediaTranscriber` trait, `av_transcriber() -> None`) — sau
> cắm Whisper local hoặc server không đụng phần còn lại.
>
> **Khung giữa kiểu NotebookLM:** trong phiên, khi **chưa có tài liệu** thì khung
> giữa chỉ hiện lời nhắc "Thêm tài liệu để bắt đầu" (không hiện chat/gợi ý/ô nhập).
> Có nguồn rồi mới bật phần hỏi-đáp + gợi ý + composer. Tránh mời chat khi chưa có gì
> để hỏi.
>
> **Cổng C3 (Media Enrichment) đã chuẩn hoá:** OCR ảnh giờ đi qua một interface
> `MediaEnricher.enrich(media) -> text` (file `enrich.rs`). Phase 1 có duy nhất bản
> **Tesseract** (nhẹ, offline, đóng gói `.dmg` gọn). Muốn nâng chất lượng sau này chỉ
> cần **thêm một implementation** — PaddleOCR (sidecar Python, local) hoặc Surya/Marker
> (server, ảnh/PDF → Markdown giữ bố cục) — **không đụng** phần trích xuất/index/tìm/
> UI. Cài đặt hiển thị engine đang dùng + trạng thái sẵn sàng.
>
> **Mức 1 — gói sẵn model embedding (tìm kiếm offline out-of-box):** app có cơ chế
> **seed model từ resources bundled** vào cache lúc chạy lần đầu (nếu cache trống) —
> nhờ vậy máy mới cài không phải tải model 120MB lần đầu. `tauri.conf.json` gói
> `resources/models` vào app; `setup()` copy vào app-data nếu trống (không có gì thì
> tự tải như cũ — vẫn chạy). Trước khi build, chạy `scripts/prepare-bundle.sh` để copy
> model đã tải sẵn (từ `~/Library/Application Support/…/models`) vào `resources/models`.
> **OCR (Tesseract/poppler) chưa gói sidecar** — vẫn gọi qua PATH (`brew`); bundling
> binary có ràng buộc dylib phức tạp, để làm riêng sau.
>
> **Sửa lỗi bản .dmg không tìm thấy ollama/tesseract/pdftoppm (GUI PATH):** app mở từ
> Finder (bản đóng gói) chạy với PATH tối giản không có `/opt/homebrew/bin`, nên các
> lệnh homebrew (`ollama`, `tesseract`, `pdftoppm`) không tìm thấy → tự-dò Ollama/model
> và OCR đều hỏng trong .dmg (dù `tauri dev` chạy tốt vì kế thừa PATH của Terminal).
> Thêm helper `tool_command()` bổ sung `/opt/homebrew/bin:/usr/local/bin:…` vào PATH
> cho mọi lệnh ngoài → detect + OCR chạy được trong bản đóng gói.
>
> **Sửa lỗi "tìm sai file toàn máy" (nguyên nhân trả lời sai, KHÔNG phải do model):**
> khi Spotlight không index (rơi vào walk theo tên file), code cũ khớp file nếu tên
> chứa BẤT KỲ token nào — kể cả token 2 ký tự. Câu "tử vi đầu số" có token "vi" →
> khớp nhầm "VISA" (visa chứa "vi") → trả về visa form. Đã sửa: token ngắn (<3 ký tự)
> phải khớp **nguyên từ** (không phải chuỗi con) nên "vi" không còn khớp "visa", còn từ
> tiếng Việt 2 âm tiết vẫn khớp khi là nguyên từ; và **xếp hạng theo số token khớp**
> (file khớp nhiều từ lên đầu). Đã verify bằng test Rust. Chú ý: E5 prefix (query:/
> passage:), RRF fusion, FTS5 đều đã đúng — bug chỉ ở khâu tìm tên file toàn máy.
>
> **AI hỏi lại khi câu quá chung / không thấy tài liệu (tương tác người–AI):** chat
> toàn máy ở trang chủ giờ không "đoán bừa" nữa. Nếu câu quá chung (vd chỉ gõ "tóm
> tắt", "phân tích", hay một từ mơ hồ) → AI **hỏi lại** kèm 2 nút: "Tìm file tên này"
> / "Hỏi AI về nội dung". Nếu đã trả lời AI nhưng **không thấy tài liệu phù hợp trên
> máy** (vd hỏi chủ đề máy chưa có file) → thay vì bỏ lửng "không tìm thấy", app gợi ý
> nút "Tìm theo tên file". Nguyên tắc: sai thì rẻ, luôn có đường đi tiếp. Nhận diện
> câu-quá-chung bằng heuristic tức thì (không tốn lượt gọi model).
>
> **Định tuyến câu hỏi theo loại (B):** chat trong phiên tự phân câu hỏi thành 4 loại
> và chọn chiến lược khác nhau — **tổng quan** (tóm tắt từng tài liệu → tổng hợp),
> **so sánh** (chạy luồng so sánh sẵn có trên 2–4 tài liệu của phiên), **liệt kê**
> (lấy rộng nhiều đoạn + nhắc model liệt kê đầy đủ), **chi tiết** (tìm đoạn cụ thể như
> cũ). Phân loại chạy tức thì bằng regex, không tốn lượt gọi model. Từ "một RAG dùng
> chung một cách" → "hiểu ý định rồi chọn đúng cách lấy dữ liệu".
>
> **Trả lời câu tổng quan bằng tóm tắt tài liệu (kiểu NotebookLM):** câu hỏi "tổng
> quan/tất cả" (tổng hợp, các tài liệu này nói về gì, chủ đề chính, overview…) giờ
> được xử lý bằng cách **tóm tắt từng tài liệu rồi tổng hợp** — thay vì gí vài đoạn
> thô cho model. Áp cho **cả chat trong phiên lẫn chat tổng ở trang chủ**. Tóm tắt
> từng file có **cache** (lần sau nhanh) và hiện tiến độ "Đang đọc & tóm tắt tài liệu
> X/N". Nhờ vậy câu tổng quan có ngữ cảnh từ TẤT CẢ tài liệu, không phải đoán từ 8
> đoạn ngẫu nhiên — cải thiện thật kể cả với model 3B (vấn đề là pipeline, không phải
> model). Điều phối hoàn toàn ở tầng TypeScript, tái dùng lệnh Rust sẵn có.
>
> **Làm sạch câu trả lời + bỏ inline-cite gây nhiễu:** prompt cũ bắt model tự ghi
> nguồn sau mỗi ý và kết bằng "kèm [nguồn]" → model 3B chép luôn chữ "[nguồn]" vào câu
> trả lời (bug (a) trong ảnh). Vì app **đã hiện chip nguồn bên dưới**, đã bỏ yêu cầu
> inline-cite (thừa + làm model nhỏ rối) và thêm hàm `clean_answer` gỡ nhãn rò rỉ
> ("[nguồn]", "[1]", echo "TRẢ LỜI:"). Output sạch hơn + model tập trung vào nội dung.
> Về câu "liệt kê chuyên sâu" (vd 14 chính tinh): cải thiện được nhờ prompt sạch +
> nhánh list lấy rộng, nhưng liệt kê ĐÚNG 100% xuyên tài liệu là trần của RAG local —
> cần đúng đoạn chứa bảng + kiến thức nền; giải triệt để thuộc Graph RAG/server.
>
> **Global Index — Bước 1b: chuyển sang global.db + scope (refactor lõi):** `setup()`
> mở **một** `global.db` (thay cho mở DB theo phiên); `AppState.db` giờ là connection
> global + `current_session`. `activate_index` → chỉ **set phiên đang xem** (không mở DB
> riêng). `delete_index` → **xoá tham chiếu** `session_documents` (giữ document — orphan).
> `index_text`/`index_sources` → ghi vào global.db rồi **link doc↔phiên**. Mọi lệnh
> truy hồi nhận **`scope`**: `session` (mặc định — lọc theo `session_documents` của phiên
> hiện tại, **cách ly tuyệt đối**) hoặc `whole` (chat tổng, toàn bộ). `search_all` **bị
> bỏ** → thống nhất `search(scope=whole)`. `index_stats` theo phiên. Mở phiên (kể cả
> phiên cũ) → tự index vào global + link (migration dần, is_current skip file đã có).
> `SearchHit`/`ChunkDetail`/`SummaryHit` thêm `doc_id` để lọc scope chính xác. Verify
> SQLite: Test 11 nghiêm ngặt (doc ngoài phiên KHÔNG rò dù điểm cao hơn) + Test 12
> (content-only global) + no-leak khi không có phiên active. sqlite-vec giữ nguyên.
>
> **Global Index — Bước 1a: schema nền (chỉ cộng thêm, chưa đổi hành vi):** thêm bảng
> `session_documents` (nhiều-nhiều session↔document, PK chống trùng tham chiếu, FK
> ON DELETE CASCADE), `watch_roots` (thư mục theo dõi — dùng từ Bước 2), `meta` (schema
> version + cờ migration). documents thêm cột `status` (discovered/extracted/indexed/
> missing) + `index_root` + `last_scan`, index `content_hash` + `status`. Helper store:
> link/unlink/session_doc_ids/doc_id_by_path/meta_get/set. Giữ nguyên chunks/vec/fts/
> facts/summaries + sqlite-vec — KHÔNG thêm engine khác. Verify SQLite thuần: Test 2
> (cùng file 2 phiên = 1 document/1 chunk/N tham chiếu), Test 4 (orphan giữ), Test 11
> (scope isolation tuyệt đối), cascade, meta — pass hết. Đây là nền; Bước 1b chuyển
> index/search sang global.db + scope; 1c chuyển session sang tham chiếu.
>
> **Global Search — Slice 3: Chat tổng tìm theo NỘI DUNG (content-based Global Chat
> Search):** trước đây chat tổng (trang chủ) chỉ tìm file theo **tên** (mdfind). Nay nó
> dùng `search_all` — **search theo nội dung đã index xuyên MỌI tài liệu** (embedding +
> FTS5 qua tất cả index phiên), nên câu "Tìm hợp đồng Vinamilk" tìm được `abc.pdf` chứa
> chữ "Vinamilk" trong nội dung **dù tên file không có**. Có AI → trả lời grounded từ
> parent_text (dedup) + citation file·trang; **Ollama OFF** → liệt kê tài liệu khớp
> nội dung (không cần LLM). Fallback tìm-theo-tên nếu không có nội dung index nào khớp.
> **Không migration single-DB rủi ro** — tận dụng nền cross-index có sẵn; dedup lưu trữ
> (single global.db + session_documents) để dành làm sau. Phạm vi đã index = mọi file
> đã thêm vào bất kỳ phiên nào. Giữ nguyên sqlite-vec, không Chroma/FAISS.
>
> **Global Search — Slice 1: Fact extraction nhẹ + FACT routing (LLM-free):** module
> `facts.rs` (regex, compile 1 lần) trích **số tiền / ngày / mã hợp đồng / phần trăm**
> từ text chunk, chuẩn hoá số tiền tiếng Việt (850 triệu / 1,2 tỷ / 850.000.000 VNĐ /
> $1.000), **loại năm & số trần** (không marker → bỏ, tránh false positive). Lưu bảng
> `facts` (doc_id, chunk_id, fact_type, value_num, currency, page) — **mọi fact trace
> về đúng chunk/trang**; xoá + rebuild khi re-index (không trùng). Command `query_facts`:
> retrieve chunk liên quan (hybrid FTS5+vector) → lấy facts gắn đúng chunk đó → trả kèm
> citation. **Chạy được khi Ollama OFF.** Router thêm nhánh **fact** (bao nhiêu tiền/
> tổng/trên X tỷ…) → format danh sách có nguồn + **tính tổng từ evidence** (dedup, cùng
> tiền tệ), không để LLM đoán số. Verify: normalize tiền + routing + tổng bằng test
> Rust/JS. Đây là Slice 1 của Global Search; seam Retriever (Slice 2) + global index
> (Slice 3) làm sau, không đổi sqlite-vec/không thêm Chroma/FAISS.
>
> **Auto-Summary Indexing (R1 — Summary Index cấp tài liệu):** mỗi tài liệu có **1
> summary riêng** (không phải chunk thường), lưu ở bảng `doc_summaries` + vector index
> riêng `doc_summaries_vec` (embedding riêng cho summary). Sinh **nền sau khi index
> xong** (`buildSummaryIndex`): tuần tự, yield giữa các tài liệu, no-op khi AI tắt →
> **không chặn import/tìm kiếm**. Gắn `source_hash` để tự làm mới khi tài liệu đổi.
> Command `summary_search` tìm ngữ nghĩa trên lớp summary → câu **tổng quan** giờ dùng
> Summary Index làm đường nhanh (tồn tại qua khởi động lại), fallback tóm-tắt-on-demand
> nếu chưa build. Đây là lớp "bao quát" bổ sung cho Parent-Child ("chi tiết"), và là
> nền cho sắp xếp theo chủ đề. Điều phối LLM ở TS (tái dùng summarizeDocuments), chỉ
> thêm Rust cho lưu trữ + embedding + tìm kiếm summary.
>
> **Bước #4 — Index versioning + re-index nền:** mỗi tài liệu lưu `pipeline_version`
> (v2 = Markdown-normalize + Parent-Child). `is_current` giờ **biết version**: file
> không đổi NHƯNG index bằng pipeline cũ → vẫn re-index (không còn skip). Mở phiên →
> `maybeUpgradeIndex` đếm doc cũ (`pipeline_outdated`) → nếu có, chạy re-index **nền**
> (không chặn dùng, tìm kiếm vẫn hoạt động), hiện "Đang nâng cấp chỉ mục (N tài liệu)".
> Nhờ vậy các phiên/file index từ trước tự động hưởng parent-child + Markdown mà không
> phải xoá thêm thủ công. Bump `PIPELINE_VERSION` ở lần thay đổi pipeline sau là đủ.
>
> **Bước #3 — Parent-Child chunking (small-to-big):** đường index giờ tìm trên **đoạn
> con nhỏ** (~600 ký tự — embed + FTS trên child → khớp chính xác) nhưng đưa cho model
> **đoạn cha lớn** (~2000 ký tự — đủ ngữ cảnh). Schema thêm 1 cột `parent_text`
> (nullable, migrate như cột `embedded`; index cũ = NULL → tự lùi về child text, không
> phá). Truy hồi: `SearchHit` mang `parent_text`; chat dùng parent làm ngữ cảnh, **dedup
> theo parent** (không gửi trùng), giữ child cho chip nguồn. Tài liệu ngắn không nhân
> đôi. Whole-machine giữ chunking đơn (không có index bền). Đã verify logic bằng test
> Rust (child nhỏ/parent lớn/ngắn-không-nhân-đôi/legacy-giữ-nguyên).
>
> **Bước #2 — Chuẩn hoá Markdown khi trích xuất:** extractor giờ xuất định dạng nhất
> quán hơn. **DOCX**: nhận diện heading qua `w:pStyle` (Heading1/Title→`#`, Heading2→
> `##`, Heading3+→`###`) và mục danh sách qua `w:numPr`→`- `. **CSV/XLSX**: xuất
> Markdown table chuẩn (`| a | b |`). **TXT/PDF**: chuẩn hoá bullet (•·*‣…) về `- `.
> **MD**: giữ nguyên. **PDF heading** cố ý KHÔNG đoán ở local (form nhiều dòng ngắn dễ
> bị nhận nhầm) — để tầng server Marker khi cần. Markdown trong text không ảnh hưởng
> tìm kiếm (FTS5 bỏ ký hiệu) nhưng giúp model hiểu cấu trúc + là nền cho Parent-Child
> chunking (#3) và sắp xếp theo chủ đề. Đã verify helper bằng test Rust.
>
> **Hardware Capability Detector (#4 — nền cho định tuyến local/server):** command
> `capability()` gộp mọi tín hiệu (RAM qua `sysctl`, số nhân CPU, Ollama cài/chạy +
> model, OCR, server) → suy ra **tier** (0 tìm file / 1 AI model nhỏ / 2 AI model lớn /
> 3 server-GraphRAG), **phân hạng máy** (low/mid/high — 8GB xếp mid nhưng chỉ tier 1
> theo quyết định dự án), **model gợi ý** theo RAM, và **cờ tính năng** (can_ai/overview/
> topic_sort/graph). Store `capability.ts` load lúc khởi động + refresh khi Ollama đổi.
> Cài đặt có khu **"Thông tin máy & khả năng"** hiển thị minh bạch (gợi ý mặc định,
> người dùng override). Đây là seam để sau cắm Graph RAG/server không sửa lõi (C2/C4).
>
> **Chọn model theo RAM máy:** Bước 2 (tải model AI) giờ là một danh sách chọn —
> qwen2.5:1.5b / 3b / 7b, kèm dung lượng + mô tả. App **tự đọc RAM máy** (`sysctl
> hw.memsize`) và **gợi ý model phù hợp** (badge "Khuyên dùng"), cảnh báo cam nếu model
> quá nặng cho RAM. Bấm "Tải" model nào thì app pull model đó (có thanh tiến độ %).
>
> **Cài đặt AI có hướng dẫn từng bước (không cần Terminal sau bước 1):** mục "Trả lời
> bằng AI" trong Cài đặt giờ tự dò 3 trạng thái — chưa cài / đã cài chưa mở / đã chạy
> chưa có model — và hiện đúng bước cần làm. **Bước 1** (bắt buộc thủ công, không né
> được): nút "Tải Ollama" mở trang tải, khách cài như app Mac bình thường + mở một
> lần. **Bước 2**: nút "Tải model qwen2.5:3b" — **app tự chạy pull giùm, có thanh tiến
> độ %** (stream qua API `/api/pull` của Ollama, sự kiện `ollama-pull-progress`) —
> khách không cần gõ lệnh. Model 3B chọn mặc định vì phù hợp máy 8GB.
>
> **Truy hồi đa dạng + lọc trùng:** trước đây câu hỏi tổng-quan ("tất cả tài liệu
> có…") hay bị dồn hết ngữ cảnh vào MỘT file và hiện đoạn trùng. Nay cả hỏi-đáp toàn
> máy (`machine_answer`) lẫn chat trong phiên (`sendMessage`) đều: **(1) lọc đoạn
> trùng** (cùng file+vị trí hoặc cùng nội dung), **(2) chọn 2 vòng** — vòng 1 lấy đoạn
> tốt nhất từ MỖI file khác nhau (trải rộng nhiều tài liệu), vòng 2 lấp đầy theo điểm.
> Nhờ vậy câu hỏi tổng-quan có ngữ cảnh từ nhiều file; câu hỏi sâu 1 file vẫn lấy đủ
> đoạn của file đó. Cải thiện chất lượng kể cả với model 3B (không phụ thuộc RAM).
>
> **Sửa "chuột xoay vòng" (beachball):** nguyên nhân là **lệnh Tauri đồng bộ mặc định
> chạy trên luồng chính** — mọi lệnh làm việc nặng (đọc/ghi ổ đĩa, gọi subprocess
> `mdfind`/`tesseract`/`pdftoppm`, gọi Ollama qua mạng, truy vấn SQLite) đều chặn
> luồng UI trong lúc chạy, khiến macOS hiện chuột xoay. Đã chuyển **27 lệnh** sang
> `#[tauri::command(async)]` (Tauri tự chạy trên luồng nền, không cần viết lại thân
> hàm) — bao gồm toàn bộ lệnh AI, tìm kiếm, OCR, index, dọn dẹp, duyệt file. Chỉ giữ
> đồng bộ 4 lệnh không đụng I/O (`ping`, `cancel_indexing`, `count_documents`,
> `av_status`). Tiện thể sửa luôn một lỗi có sẵn: một hàm nội bộ (`retrieve_scored`)
> bị gắn nhầm attribute `#[tauri::command]` từ trước — có thể gây lỗi biên dịch, đã gỡ.
>
> **Đổi ngôn ngữ Việt / English:** hệ thống i18n (`src/lib/i18n.ts`) với store `locale`
> + hàm dịch `$t("key")` có nội suy biến; từ điển đầy đủ vi + en. Công tắc ngôn ngữ
> trong **Cài đặt → Language** (English / Tiếng Việt), lưu vào `settings.json`, nhớ
> qua các lần mở app. Toàn bộ giao diện (nav, trang chủ, sidebar, workspace, xem
> trước, dọn dẹp, cài đặt, banner quyền, ghi chú, nhãn loại file, trạng thái lõi) đã
> dịch. Chuỗi lỗi từ Rust (backend) vẫn tiếng Việt — có thể i18n sau.
>
> **OCR cả PDF scan:** khi một PDF **không có lớp chữ** (bản scan), app tự **rã từng
> trang thành ảnh** (poppler `pdftoppm`) rồi OCR mỗi trang (Tesseract vie+eng), giới
> hạn ~20 trang đầu để không quá lâu. Nhờ vậy giấy tờ scan (CMND, hộ khẩu, giấy khai
> sinh…) cũng tìm/hỏi/tóm tắt được. Cần cài thêm: `brew install poppler`.
>
> **T7 — OCR ảnh có chữ (vie+eng):** ảnh (png/jpg/…) thêm vào phiên được **OCR bằng
> Tesseract** (tiếng Việt + Anh) → text đi chung đường index/tìm/hỏi/so sánh như tài
> liệu. Ảnh không có chữ → lưu nhưng bỏ qua bước index nội dung. Xem trước ảnh hiển
> thị **văn bản OCR + tóm tắt**. Cần cài trên máy: `brew install tesseract
> tesseract-lang`; chưa cài thì app báo lỗi rõ ràng (không sập).
>
> **Tự nhận diện hỏi/yêu cầu vs tìm (auto-route):** khi AI bật, app tự đoán ý —
> **câu hỏi** (có "?", từ để hỏi đâu/gì/nào/bao nhiêu…) hoặc **câu yêu cầu** (tóm tắt,
> so sánh, giải thích, liệt kê, giúp tôi…) → AI đọc file & trả lời; **từ khoá / tên
> file** kiểu Spotlight (dù vài chữ) → chỉ tìm file nhanh, không tốn AI. Kết quả tìm
> file có nút "Trả lời bằng AI về câu này →". Phân loại tức thì bằng heuristic
> (không gọi model); có nút nâng cấp AI khi đoán chưa trúng.
>
> **Tìm file không phụ thuộc Spotlight:** nếu Spotlight (`mdfind`) rỗng (bị tắt/chưa
> index thư mục Nhà — có máy bị vậy), app tự **duyệt thư mục Nhà và khớp theo TÊN
> file** (bỏ qua Library/ẩn, có giới hạn để không treo). Nhờ vậy tìm file cả máy vẫn
> chạy dù Spotlight tắt. Hạn chế: fallback này chỉ khớp **tên file**, không tìm được
> theo nội dung bên trong (muốn tìm nội dung cần bật lại Spotlight).
>
> **Gợi ý câu hỏi kiểu AI + rút từ khoá:** câu hỏi gợi ý ở khung chat trang chủ giờ
> do **AI tự sinh** dựa trên tên file người dùng thực sự có (không hardcode). Và khi
> hỏi toàn máy, app **rút từ khoá bằng AI trước khi gọi Spotlight** — nên câu hỏi
> tiếng Việt tự nhiên ("Hồ sơ Visa của tôi để đâu?") được chuyển thành từ khoá
> ("Visa"…) để `mdfind` tìm ra, thay vì tìm cả câu (trước đây không ra gì).
>
> **Nhắc cấp quyền tự động (Mac + Win):** app tự kiểm tra bằng cách thử đọc
> Desktop/Documents/Downloads (canary). Nếu bị chặn → hiện **banner** ở đầu trang chủ
> + Cài đặt: giải thích ngắn gọn, nút **"Mở Cài đặt"** (mở đúng thẳng
> Riêng tư & Bảo mật trên Mac, Windows Security trên Win) + **"Kiểm tra lại"**. Không
> cần người dùng tự mò menu hệ thống.
>
> **Welcome page = khung chat toàn máy (bỏ toggle phạm vi):** trang chủ giờ là một
> **hộp chat** — gõ câu hỏi, Enter, nhận trả lời hội thoại (bong bóng câu hỏi phải,
> trả lời AI + chip nguồn bấm được bên trái). Không còn "Toàn máy / Trong phiên"; chỉ
> còn MỘT luồng: hỏi gì cũng tìm khắp máy qua Spotlight rồi AI trả lời (nếu tắt AI,
> hiện danh sách file khớp thay vì câu trả lời).
>
> **Sửa `mdfind` không ra kết quả:** trước đây giới hạn tìm trong thư mục Nhà
> (`-onlyin`); nay tìm **toàn ổ đĩa** (Spotlight mặc định) + có **fallback theo tên
> file** nếu tìm nội dung không ra gì. Nếu vẫn không ra kết quả, khả năng app chưa
> được cấp **Full Disk Access** — xem ghi chú vận hành bên dưới.
>
> **Cơ chế hỏi-đáp:** gõ câu hỏi → **Spotlight tìm vài file liên quan khắp máy →
> app đọc NGAY mấy file đó (theo yêu cầu) → embedding chọn đoạn hợp nhất → LLM trả
> lời grounded** kèm trích dẫn. Nhờ Spotlight thu hẹp cả ổ xuống ~5 file, việc này
> khả thi trên 8GB mà không cần index trước cả máy. Chậm hơn hỏi trong phiên (phải
> đọc file lúc hỏi) nhưng phủ toàn máy.
>
> **Vận hành — nếu không ra kết quả:** vào **System Settings → Privacy & Security →
> Full Disk Access**, bật cho app (hoặc cho Terminal nếu chạy `tauri dev`), rồi khởi
> động lại app. macOS chặn đọc Desktop/Documents/Downloads nếu chưa cấp quyền này,
> dù `mdfind` không báo lỗi (chỉ trả về rỗng).
>
> **Thêm nguồn = kéo-thả (bỏ Duyệt máy):** cột trái giờ có "TRONG PHIÊN" + vùng
> **kéo-thả file/thư mục** (hoặc nút Thêm file / Thêm thư mục). Kéo từ Finder vào là
> thêm ngay + tự index. Không còn cây duyệt toàn máy.
>
> **Bấm nguồn → PDF nhảy đúng trang:** khung xem trước PDF được gắn lại (remount) khi
> đổi trang nên `#page=N` thật sự nhảy tới trang được trích dẫn.
>
> **Cột phải (xem trước) — tóm tắt + trích dẫn:** thay khối "nội dung trích xuất" thô
> bằng **Tóm tắt AI** (nút bấm, khi bật Ollama). Khi bấm một **nguồn** ở chat: hiện
> hộp **"Đoạn được trích dẫn"** với đúng đoạn văn + nhảy PDF tới đúng trang
> (`#page=`). Văn bản đầy đủ vẫn xem được trong mục thu gọn.
>
> **Mở rộng truy vấn (query-rewriting):** khi bật AI, trước khi tìm, app nhờ model
> tạo thêm 2-3 cụm từ khoá (gồm bản tiếng Anh) rồi tìm bằng cả câu gốc lẫn biến thể,
> gộp theo thứ hạng tốt nhất — giúp câu hỏi tiếng Việt tìm ra tài liệu tiếng Anh.
>
> **Khung app (Nền-6):** thanh điều hướng dọc bên trái (rail) với 4 mục — **Phiên**
> (notebook, đầy đủ) · **Duyệt máy** · **Dọn dẹp** · **Cài đặt**. Ba mục sau là khung
> chờ ("Sắp có"), điền dần. Định vị: xương sống là "lớp dữ liệu cá nhân + AI cục bộ"
> (NotebookLM + Khoj + Obsidian); Cleaner là tiện ích phụ.
>
> **Dọn dẹp (Cleaner):** chọn một thư mục → quét metadata (nhẹ) → xem **file lớn nhất**
> và **file trùng lặp** (so kích thước rồi hash để chắc; mỗi nhóm tự chừa 1 bản "giữ
> lại"). Xoá là **chuyển vào Thùng rác** macOS (khôi phục được), có xác nhận. Tiện
> ích phụ, không đụng AI/embedding.
>
> **Cột trái = cây toàn máy (Nền-5):** vào phiên, cột trái là **cây thư mục cả máy**
> (Nhà/Desktop/Documents/Downloads), **tải dần từng thư mục** khi mở (nhẹ, chỉ đọc
> metadata — không quét cả ổ). Mỗi thư mục/file có **ô tick** để đưa vào/bỏ khỏi
> phạm vi AI của phiên; mục đã vào phiên hiện dấu ✓. Bấm tên file để xem trước (bất
> kỳ file nào trên máy, không cần đã ở trong phiên). **AI (tìm/index) chỉ chạy trên
> mục đã tick** — đúng ranh giới "duyệt cả máy được, AI thì có chọn lọc" cho máy 8GB.
>
> _Ghi chú:_ bản này bỏ tạm bộ lọc tên/loại và modal chọn file cũ (thay bằng cây);
> có thể thêm lại bộ lọc sau. "Cleaner" (xem dung lượng/trùng lặp, dọn) là tính năng
> phụ, làm sau.
>
> **Trang chủ (Nền-3):** mở app hiện **lưới các phiên** (như notebook của
> NotebookLM) — mỗi thẻ có tên, số nguồn theo loại, ngày tạo; tạo/đổi tên/xoá phiên
> ngay trên thẻ. Bấm thẻ để vào phiên; trong phiên có nút **⌂ Trang chủ** để quay
> lại lưới. Trong mỗi phiên, khung giữa là **một thanh lệnh lớn** (giao diện AI
> grounded, sẵn sàng cho LLM).

**Đã xong:**
- **T0 — App Shell:** khung 3 vùng, định tuyến, cầu `ping`.
- **T1 — Quyền truy cập & Phiên làm việc:** thêm thư mục (quét file kiểu Obsidian)
  hoặc file rời; danh sách nguồn của phiên; **lưu/khôi phục phiên** qua
  `tauri-plugin-store` (JSON). Cột **Xem trước** giờ là Quick Look thật:
  - Ảnh xem trực tiếp, audio nghe được, video phát được, PDF nhúng xem luôn
    (qua asset protocol — phát trực tiếp từ đĩa, không tải cả file vào bộ nhớ).
  - Các loại tài liệu chữ khác (docx/txt/md/csv/xlsx) hiện thẻ thông tin +
    ghi chú "nội dung có ở T2" (chưa trích xuất text).
  - Ngày sửa đổi, nút **Hiện trong Finder**, nút **Sao chép đường dẫn**.
  - Khi chưa chọn gì: **tổng quan phiên** (số nguồn theo loại, tổng dung lượng).
- **T2 — Trích xuất văn bản đa định dạng:** bóc text sạch từ **PDF, DOCX, TXT/MD,
  CSV/XLSX** ở lõi Rust, chuẩn hoá thành **khối text + vị trí (locator)** để trích
  dẫn ngược sau này (Trang / Đoạn / Dòng / Hàng / Sheet). Chọn một tài liệu →
  nội dung trích xuất hiện ngay trong cột Xem trước. File hỏng báo lỗi rõ, không
  sập app. PDF scan (không có lớp text) sẽ báo "cần OCR (T7)". **Chưa** lưu vào
  SQLite — đó là T3.
- **T3 — Chunking + Embedding + Index:** cắt text thành đoạn (chunk ~800 ký tự,
  giữ locator), tạo **embedding** bằng model **MultilingualE5Small** (384 chiều,
  đa ngôn ngữ, tiếng Việt) chạy local, lưu vào **một file SQLite** với
  **sqlite-vec** (vector) + **FTS5** (từ khoá). Index **tăng dần** và **chống
  trùng** (file không đổi → bỏ qua; file đổi → index lại, không nhân đôi). Nút
  **Lập chỉ mục** ở sidebar, hiện trạng thái "N đoạn · M tài liệu · Xs". Chưa có
  ô tìm kiếm (đó là T4). Model lấy theo kiểu **cache**: có sẵn thì dùng, chưa có
  thì tải một lần rồi offline mãi.
- **T4 — Tìm kiếm ngữ nghĩa:** ô tìm ở **vùng giữa** (đã bỏ ⌘K), **hybrid**
  vector + FTS5 (hợp nhất bằng Reciprocal Rank Fusion). Mỗi kết quả kèm **trích
  dẫn nguồn** (tên file + Trang/Đoạn/Dòng…) và nhãn "ngữ nghĩa"/"từ khoá"; bấm →
  mở tài liệu bên phải, cuộn tới & làm nổi bật đúng đoạn. Cột trái thêm **bộ lọc**
  theo tên + theo loại (Tài liệu/Ảnh/Audio/Video).

---

## Ngăn xếp đã khoá (không đổi khi chưa duyệt lại)

| Lớp        | Chốt                                   |
| ---------- | -------------------------------------- |
| Shell      | Tauri 2.x (Rust + webview OS)          |
| Lưu trữ    | Một file SQLite _(dùng từ T3)_         |
| Từ khoá    | FTS5 _(dùng từ T3)_                     |
| Vector     | sqlite-vec, chung file SQLite _(T3)_   |
| Embedding  | 384 chiều · đa ngôn ngữ · tiếng Việt   |
| Frontend   | Svelte 5 + Vite 6 + TypeScript         |
| Plugins    | dialog, store, opener, clipboard-manager |
| Trích xuất | pdf-extract, calamine, csv, zip+quick-xml (docx) |
| Index      | fastembed (MultilingualE5Small, ONNX), rusqlite (bundled), sqlite-vec, FTS5 |

> **Lần lập chỉ mục ĐẦU TIÊN:** nếu model chưa có trong cache, app tải model
> (~120MB) một lần từ mạng, rồi lưu ở thư mục dữ liệu app và dùng offline mãi.
> Nếu bạn đã có sẵn bản ONNX của multilingual-e5-small, có thể trỏ app vào đó để
> khỏi tải (báo mình đường dẫn). Lần build Rust đầu cũng lâu hơn vì thêm
> ONNX Runtime.

> Phiên làm việc (T1) chỉ đụng đúng thư mục/file bạn chọn qua hộp thoại; quét file
> làm ở lõi Rust (`std::fs`) trên đúng path đó — không đụng gì ngoài phiên.
>
> **Về asset protocol (xem trước ảnh/audio/video/PDF):** vì nguồn có thể nằm ở
> bất kỳ đâu trên máy (do chính bạn chọn), scope được đặt rộng (`**`) thay vì giới
> hạn một thư mục cố định — đây là lựa chọn có chủ đích cho một app cá nhân chạy
> offline, không phải sơ suất. Không ảnh hưởng gì ra mạng vì app không có kết nối
> ra ngoài.

---

## Yêu cầu môi trường (cài một lần trên máy của bạn)

1. **Node.js** ≥ 18 (khuyến nghị 20+).
2. **Rust** (rustup): https://www.rust-lang.org/tools/install
3. **Phụ thuộc hệ thống của Tauri** theo OS — xem
   https://tauri.app/start/prerequisites/ :
   - **Windows:** Microsoft C++ Build Tools + WebView2 (Win 11 có sẵn).
   - **macOS:** Xcode Command Line Tools (`xcode-select --install`).

---

## Chạy thử (dev, có kết nối lõi Rust)

```bash
npm install
npm run tauri dev
```

Cửa sổ app mở ra. Chip trên góc phải chuyển **xanh** và hiện `lõi v0.1.0`
→ cầu Rust ↔ UI hoạt động. Tab **Chào mừng / Giới thiệu** ở giữa để kiểm tra
định tuyến nội bộ.

> Chạy `npm run dev` (không có `tauri`) chỉ mở giao diện trong trình duyệt;
> khi đó chip báo **"chưa kết nối lõi"** — đúng như thiết kế, vì không có lõi Rust.

---

## Đóng gói file cài (nghiệm thu trên máy bạn)

Tauri build theo **từng OS** — build trên OS nào ra installer cho OS đó:

```bash
# Trên Windows → ra bộ cài .exe (NSIS)
npm run tauri build

# Trên macOS → ra .dmg / .app
npm run tauri build
```

File ra nằm ở `src-tauri/target/release/bundle/`.

## Bảo mật

Xem [BAO-MAT.md](BAO-MAT.md): dữ liệu đi đâu, két sắt, API key trong Keychain/Credential Manager, chuyển file an toàn, sao lưu có mật khẩu, và những gì người dùng nên bật thêm (FileVault/BitLocker). Thống kê sử dụng tự nguyện, ẩn danh và cách dựng máy nhận miễn phí bằng Google Sheets: [THU-THAP-DU-LIEU.md](THU-THAP-DU-LIEU.md).

## Phát hành bản mới cho người dùng (miễn phí)

1. Tăng số phiên bản ở `package.json`, `src-tauri/tauri.conf.json` và `src-tauri/Cargo.toml` (VD `1.0.0` → `1.0.1`).
2. Gắn tag và đẩy lên: `git tag v1.0.1 && git push origin v1.0.1`.
3. Workflow **Phát hành bản mới** (`.github/workflows/release.yml`) tự build 6 file cài — Mac Apple Silicon / Mac Intel / Windows, mỗi loại có **Đầy đủ** và **Gọn nhẹ** — đặt tên dễ hiểu (`BIZZTALK-v1.0.1-Windows-DayDu.exe`…) và tạo bản phát hành **nháp** với ghi chú lấy từ `GHI-CHU-PHAT-HANH.md`.
4. Mở trang Releases trên GitHub, kiểm tra rồi bấm **Publish**.

Nút **Cài đặt → Giới thiệu → Kiểm tra bản mới** trong app so phiên bản đang cài với bản phát hành mới nhất của chính kho này (địa chỉ kho được gắn lúc build bởi workflow; bản tự build trên máy không có nút này). Kho phải **công khai** thì người dùng mới tải được và nút mới kiểm tra được.

---

## Kiểm tra frontend không cần Rust

```bash
npm run check   # svelte-check: kiểm lỗi type/template
npm run build   # vite build → dist/
```

---

## Cấu trúc

```
src/                     # Frontend Svelte
  App.svelte             # Khung: top bar + lưới 3 vùng
  lib/
    bridge.ts            # Điểm DUY NHẤT gọi lõi Rust (invoke)
    stores/view.ts       # Định tuyến nội bộ của vùng làm việc
    stores/ui.ts         # Trạng thái mở command palette (⌘K)
    components/          # Toolbar, Sidebar, Workspace, PreviewPanel, CommandPalette
      views/             # WelcomeView, AboutView
src-tauri/               # Lõi Rust
  src/lib.rs             # Lệnh `ping` + hàm run()
  src/main.rs            # Entry point
  tauri.conf.json        # Cấu hình cửa sổ + đóng gói
  capabilities/          # Quyền core cho cửa sổ chính
  icons/                 # Icon đa nền tảng (source.png để tạo lại)
```

Tạo lại toàn bộ icon từ ảnh nguồn (nếu cần):

```bash
npm run tauri icon src-tauri/icons/source.png
```

---

## Nghiệm thu T0

- [ ] `npm run tauri dev` mở cửa sổ trên **Windows** và **macOS**.
- [ ] Hiển thị đủ **3 vùng** (Nguồn · Vùng làm việc · Xem trước).
- [ ] Segmented control ở vùng giữa (định tuyến nội bộ) hoạt động.
- [ ] **⌘K** mở command palette tìm kiếm; **esc** đóng.
- [ ] Chip trạng thái chấm **xanh** + `Lõi v0.1.0` (cầu Rust ↔ UI trả về đúng).
- [ ] `npm run tauri build` ra file cài chạy được trên mỗi OS.

## Nghiệm thu T1

- [ ] Nút **Thư mục** mở hộp thoại, chọn một thư mục → file bên trong hiện thành cây (kiểu Obsidian).
- [ ] Nút **File** thêm được một hoặc nhiều file rời.
- [ ] Chọn **ảnh** → xem trực tiếp trong cột Xem trước (không phải icon).
- [ ] Chọn **audio** → có thanh phát, nghe thử được.
- [ ] Chọn **PDF** → nhúng xem được trang đầu.
- [ ] Chọn tài liệu khác (docx/txt/xlsx…) → hiện thẻ thông tin + ghi chú "T2".
- [ ] Nút **Hiện trong Finder** mở đúng thư mục chứa file trong Finder.
- [ ] Nút **Sao chép đường dẫn** copy đúng, đổi chữ thành "Đã sao chép".
- [ ] Khi chưa chọn nguồn nào (nhưng phiên có nguồn) → thấy **tổng quan phiên**.
- [ ] Nút **×** gỡ được thư mục hoặc file rời khỏi phiên.
- [ ] **Đóng app rồi mở lại** → phiên khôi phục đúng (folder + file như cũ).
- [ ] Chỉ nguồn trong phiên bị đọc; không có thư mục nào khác bị đụng tới.

## Nghiệm thu T2

- [ ] Chọn **PDF** (loại có text) → thấy nội dung theo **Trang 1, 2, …**.
- [ ] Chọn **DOCX** → thấy nội dung theo **Đoạn 1, 2, …**.
- [ ] Chọn **TXT/MD** → thấy nội dung theo **Dòng N**.
- [ ] Chọn **CSV** → thấy từng **Hàng N**.
- [ ] Chọn **XLSX** → thấy **Sheet · Hàng N** (đủ các sheet).
- [ ] Tiếng Việt hiển thị đúng, không lỗi font/mã.
- [ ] Chọn một **PDF scan** (ảnh chụp) → báo "cần OCR (T7)", không sập.
- [ ] Mở một file hỏng/không đọc được → báo lỗi rõ, app vẫn chạy bình thường.

## Nghiệm thu T3

- [ ] Thêm vài tài liệu vào phiên → bấm **Lập chỉ mục**.
- [ ] Lần đầu: model tải/nạp xong, hiện "N đoạn · M tài liệu · Xs" (đo được thời gian).
- [ ] Bấm **Lập chỉ mục** lại (không đổi file) → nhanh, báo "bỏ qua" (không nhân đôi).
- [ ] Sửa/đổi một file rồi index lại → chỉ file đó được index lại, tổng chunk không phình sai.
- [ ] Đóng app mở lại → chỉ mục vẫn còn (một file `index.db` trong thư mục dữ liệu app).
- [ ] (Tầng dữ liệu — KNN + FTS + chống trùng đã được kiểm bằng test riêng; giao diện tìm kiếm là T4.)

## Nghiệm thu T4

- [ ] Gõ **"chi phí nuôi thú cưng"** → ra đoạn viết "tiền thức ăn cho chó" (dù không trùng chữ).
- [ ] Mỗi kết quả có **tên file + vị trí** (Trang/Đoạn/Dòng…) và nhãn ngữ nghĩa/từ khoá.
- [ ] Bấm một kết quả → cột phải mở đúng tài liệu, cuộn tới & làm nổi bật đoạn đó.
- [ ] Xoá ô tìm → quay lại màn Chào mừng/Giới thiệu.
- [ ] Bên trái: gõ **lọc theo tên** thu hẹp danh sách; bấm chip **loại** (Tài liệu/Ảnh/…) lọc đúng.
- [ ] Tìm khi chưa lập chỉ mục → báo gợi ý bấm "Lập chỉ mục" (không lỗi).

## Nghiệm thu Nền-2 (nhiều phiên)

- [ ] Đầu sidebar có nút chọn phiên; bấm → menu liệt kê các phiên.
- [ ] "+ Phiên mới" tạo phiên trống, tự chuyển sang phiên đó.
- [ ] Thêm nguồn ở phiên A, đổi sang phiên B → B **không** thấy nguồn của A.
- [ ] Tìm kiếm ở phiên B chỉ trả kết quả trong nguồn của B (chỉ mục tách biệt).
- [ ] Đổi tên (✎) và xoá (×) phiên hoạt động; không xoá được phiên cuối cùng.
- [ ] Đóng/mở lại app → về đúng phiên đang mở, các phiên còn nguyên.

## Nghiệm thu Nền-3 (trang chủ)

- [ ] Mở app → thấy **lưới các phiên** (không vào thẳng workspace).
- [ ] Mỗi thẻ hiện tên + số nguồn theo loại + ngày tạo.
- [ ] Thẻ **＋ Phiên mới** tạo phiên và vào luôn.
- [ ] Bấm một thẻ → vào phiên đó (sidebar + thanh lệnh + xem trước).
- [ ] Nút **⌂** trên toolbar quay lại trang chủ.
- [ ] Đổi tên (✎) / xoá (×) ngay trên thẻ ở trang chủ hoạt động.

## Nghiệm thu Nền-4 (trình duyệt file)

- [ ] Nút **Thêm nguồn** (hoặc "Duyệt máy tính" khi phiên trống) mở trình duyệt.
- [ ] Thấy lối tắt Nhà/Desktop/Documents; bấm đi vào được các thư mục con.
- [ ] Breadcrumb + nút ↑ điều hướng đúng.
- [ ] Tick chọn được **cả thư mục lẫn file**, đếm đúng số "Đã chọn N mục".
- [ ] Bấm **Thêm** → các mục vào phiên, tự lập chỉ mục (thấy tiến trình).
- [ ] macOS có thể hỏi quyền truy cập Desktop/Documents lần đầu — cho phép là được.
- [ ] Không có chuyện app quét cả ổ đĩa; chỉ đụng thứ bạn chọn.

## Nghiệm thu Nền-5 (cây toàn máy)

- [ ] Vào phiên → cột trái hiện Nhà/Desktop/Documents/Downloads.
- [ ] Bấm một thư mục → **tải dần** nội dung bên trong (không đơ, không tải cả ổ).
- [ ] Tick ô vuông một thư mục/file → vào phiên (dấu ✓), tự lập chỉ mục.
- [ ] Bỏ tick → ra khỏi phiên.
- [ ] Bấm **tên** một file bất kỳ (kể cả chưa vào phiên) → cột phải xem trước được.
- [ ] Tìm kiếm chỉ ra kết quả trong các mục đã tick của phiên.
- [ ] Đổi sang phiên khác → dấu ✓ đổi theo phạm vi của phiên đó.
- [ ] Tick thư mục **>15 tài liệu** → app hỏi xác nhận trước khi index.
- [ ] Đang index → thấy **giây đã chạy** tăng dần + nút **Huỷ**; bấm Huỷ → dừng sớm, phần đã xong vẫn được giữ (không phải index lại từ đầu lần sau).

## Nghiệm thu LLM (Ollama)

- [ ] Cài + chạy Ollama (`ollama serve`), đã có `qwen2.5:3b`.
- [ ] Mở **Cài đặt** → thấy "Ollama đang chạy · N model"; chọn được model; bật/tắt được.
- [ ] Trong phiên có nguồn đã index: gõ câu hỏi → hiện **thẻ "Trả lời bằng AI"** ở trên (chờ vài giây), **các đoạn nguồn thật vẫn ở dưới**.
- [ ] Câu trả lời bám vào nguồn; hỏi thứ không có trong nguồn → AI nói "không tìm thấy trong nguồn".
- [ ] Tắt Ollama → tìm kiếm vẫn chạy (chỉ còn đoạn trích, không có thẻ AI).
- [ ] Không có kết nối ra mạng ngoài (chỉ localhost:11434).

> **Fix 1b — session refs + chat per-phiên:** (1) Sau 1b, search trong phiên lọc theo
> `session_documents`; link lúc index bị lệch (refs < docs) → search phiên trả rỗng
> ("không có trong nguồn"). Thêm `sync_session_refs(session_id, paths)` — khi mở phiên,
> đồng bộ link TẤT CẢ file của phiên (theo danh sách frontend giữ) vào global +
> gỡ ref thừa; file đã ở global thì tìm được ngay, không phụ thuộc thời điểm index.
> (2) `messages` là store global đơn → chat lẫn giữa các phiên. Chuyển sang **chat theo
> từng phiên** (`chatBySession` map + `loadSessionChat` khi đổi phiên) — mỗi phiên giữ
> hội thoại riêng, đổi phiên nạp đúng của phiên đó.

> **Fix: PDF panic (font Nhật) + OCR jpn.** Crate `pdf-extract` panic (unwrap trên
> FromUtf8Error) với PDF có CMap font tiếng Nhật (Shift-JIS) → file bị bỏ qua lặng lẽ,
> không vào global. Cô lập panic (thread riêng) đã có, nhưng nay **panic/lỗi pdf-extract
> → fallback OCR** thay vì drop file. OCR thử `vie+eng+jpn` (fallback `vie+eng` nếu chưa
> cài pack jpn). Nhờ vậy PDF tiếng Nhật (vd giấy tờ/chứng chỉ) được OCR + index + tìm
> được, thay vì biến mất khỏi kho.

> **Global Index — Bước 1c: dọn foundation frontend (reconcile refs).** Vá 2 mép hở sau
> khi chuyển sang global.db: (1) gỡ file/thư mục khỏi phiên trước chỉ đổi state frontend,
> KHÔNG gỡ tham chiếu global → file vẫn hiện trong search phiên tới khi mở lại. Nay
> `removeLooseFile`/`removeFolder` gọi `reconcileRefs()` (syncSessionRefs ngay) → gỡ ref
> tức thì. (2) Sau khi xoá phiên, phiên active mới cũng reconcile refs cho chắc. Các
> đường add→runIndex (link khi index) + open→sync + delete→unlink đã phủ; giờ remove
> cũng phủ. Foundation hoàn chỉnh: add/remove/open/delete phiên đều giữ session_documents
> đúng, scope isolation ổn định.

> **Selective Indexer — Bước 2a: UI chọn thư mục theo dõi + watch_roots.** Khu "Thư mục
> theo dõi" trong Cài đặt: chips gợi ý (Documents/Desktop/Downloads — bật/tắt), danh sách
> đang theo dõi + Gỡ, nút "Thêm thư mục…" (dùng picker sẵn có). CRUD lưu bảng `watch_roots`
> trong global.db (list/suggested/add/remove/enabled). CHƯA quét/index gì — chỉ quản lý
> danh sách (Scanner ở Bước 2b, Worker ở Bước 3). UX đúng thiết kế: user chỉ chọn thư mục,
> không có nút "Index" — nền tự lo (sẽ nối ở bước sau). Ghi chú loại trừ hệ thống/cache/
> .git/node_modules/file lớn. Verify: braces + type-check + build + chụp UI.

> **Selective Indexer — Bước 2b: Metadata Scanner.** Module `scan.rs`: walk thư mục theo
> dõi, áp exclusions (system/Library/cache/.git/node_modules/hidden/venv/build…), lọc ext
> hỗ trợ, `stat` (path/size/mtime) — KHÔNG đọc nội dung, KHÔNG hash, KHÔNG embed
> (metadata-first → nhẹ, quét chục nghìn file trong giây). Ghi `documents` với
> `status='discovered'` (hoặc `skipped_large` nếu vượt policy). **IndexPolicy theo RAM**
> (8GB=50MB, 16GB=200MB) — không hard-code vào pipeline; file lớn vẫn tạo metadata, chỉ
> không extract. `upsert_discovered` không hạ cấp doc đã `indexed`. Cả 2 path index nay
> set `status='indexed'` khi index xong → không "indexed giả". `discovered` **tự động
> KHÔNG vào content/vector retrieval** (chưa có chunk) nhưng **filename search thấy**
> (`filename_index_search` + mdfind). Scan chạy khi mở app + khi thêm/bật thư mục. Cài
> đặt hiện "N file đang chờ lập chỉ mục". Verify Rust: exclusions/oversized/policy +
> vòng đời discovered→filename✓/content✗→indexed→content✓. Worker (extract→embed nền) +
> Resource Guard + reconciliation ở Bước 3.

> **Fix chống bịa ở chat tổng (grounding).** Khi hỏi về file đang `discovered` (chưa index
> nội dung), `searchAll` rỗng → trước đây fallback `machineAnswer` để LLM 3B trả lời tự do
> → BỊA (vd "kiến trúc… có vẻ như sẽ…"), vi phạm nguyên tắc grounded. Nay: searchAll rỗng
> → KHÔNG gọi LLM tự do, mà báo thật "Chưa có nội dung đã lập chỉ mục" + liệt kê file khớp
> tên (kèm số file đang chờ lập chỉ mục). Đúng ranh giới discovered/indexed. Ca searchAll
> trả hit YẾU (từ file khác) → cần relevance floor / lazy-index (Bước 3) — file discovered
> phải được index nội dung mới trả lời đúng.

> **Selective Indexer — Bước 3: Background Worker + Resource Guard.** Biến file `discovered`
> → `indexed` tự động ở nền. `index_next_discovered` xử lý **1 file/lần** (extract → chunk
> parent-child → embed → store, set status='indexed' + facts), chọn file NHỎ trước (quick
> win, nhẹ RAM). **Resource Guard:** đọc RAM khả dụng (`vm_stat` free+inactive) → nếu <900MB
> thì hoãn tick (paused='ram', back off 4s). Extract lỗi → mark 'failed' (không retry vô
> hạn). Frontend điều phối vòng lặp (watch.ts `startWorker`): 1 file rồi kiểm lại; **nhường
> khi đang chat** (cờ `aiBusy` set quanh sendMessage/Home ask); **công tắc Tạm dừng** thủ
> công; nhịp nhẹ (400ms giữa file, idle poll 30s khi hết). Worker chạy tự động sau scan lúc
> mở app. Cài đặt hiện "Đang lập chỉ mục nền… còn N file" + nút Tạm dừng/Tiếp tục. File
> worker-index vào global (chat tổng thấy), không tự gắn phiên. CHƯA: lazy-index (query đẩy
> ưu tiên) + Watcher realtime — Phase sau. Crash-safe: chỉ 'indexed' khi vector đã commit.

> **Fix Worker kẹt (OCR chặn hàng đợi).** Triệu chứng: indexed đứng yên, worker treo ở 1
> file. Gốc: worker gọi `extract_text` → với ảnh/PDF-scan sẽ chạy OCR (rasterize+Tesseract,
> hàng chục giây/treo trên 8GB) → chặn cả 219 file. Sửa: (1) `extract_text_fast` (no-OCR)
> cho worker — ảnh/PDF-scan bị từ chối nhanh, đánh `needs_ocr` (rời hàng đợi, vẫn index
> được qua phiên). (2) Mark `indexing` TRƯỚC khi xử lý → file làm treo/crash không bị thử
> lại vô hạn (crash-safe). (3) Lỗi tạm (model/embed) reset về `discovered` để thử lại. (4)
> Hạ ngưỡng Resource Guard 900→500MB (macOS free+inactive thấp là bình thường, 900 quá thận
> trọng). Kết quả: worker chỉ index file text nhanh (docx/txt/csv/xlsx/PDF-text), gặm hàng
> đợi trơn; ảnh/scan để dành OCR qua phiên hoặc pass riêng sau.

> **Fix Worker không chạy (loop chết lặng).** Chẩn đoán: DB không có nhóm 'indexing' (worker
> mark 'indexing' trước khi xử lý) → indexNextDiscovered CHƯA từng được gọi → vòng lặp chết
> ngay tick đầu. Gốc: (1) dòng kiểm pause `get(aiBusy)` nằm NGOÀI try/catch — nếu store lỗi
> init (thứ tự import) thì throw, loop chết lặng; (2) startWorker chained sau runScan().then
> — runScan lỗi thì worker không start. Sửa: bọc TOÀN BỘ tick trong try/catch, đọc aiBusy
> phòng thủ (throw→busy=false), tách startWorker chạy độc lập (không đợi scan), thêm log
> console `[worker] started/tick` để soi. Worker giờ xử lý ngay file discovered có sẵn.

> **Fix Worker kẹt THẬT — file khóa Word `~$`.** Log Rust chỉ thẳng: worker treo ở
> `/Downloads/~$ ...docx` — đây là FILE KHÓA TẠM của Word (`~$tênfile.docx`), đuôi .docx
> nhưng nội dung binary rác → quick-xml parse TREO vô hạn. Sửa: (1) Scanner loại file
> `~$*`, `~*`, `*.tmp`, `.~*` ngay khi quét (không vào hàng đợi). (2) Worker guard: file
> `~$` → mark 'failed' TỨC THÌ (không đợi extract). (3) Reset 'indexing'→'discovered' lúc
> mở app (crash recovery) để file kẹt được xử lý lại. (4) Timeout frontend 120s làm lưới
> an toàn cho file treo khác. Đây là lý do worker "chạy vài file rồi đứng" — gặp file ~$.

> **Fix Worker DEADLOCK (khóa Mutex kép).** Gốc thật của "worker đứng sau file ảnh":
> nhánh xử lý ảnh/lỗi-extract khóa `state.db` lần 1 (mark needs_ocr), CHƯA thả guard, rồi
> `let remaining = { state.db.lock() lần 2 }` — Mutex không re-entrant → DEADLOCK vĩnh viễn
> → lệnh Rust không return → vòng lặp chết. Sửa: tái dùng 1 guard cho cả mark + đếm remaining
> (drop trước khi return). Thêm: next_discovered ưu tiên tài liệu text trước ảnh (ảnh cần
> OCR để cuối). Các nhánh khác đã tái dùng/thả guard đúng — chỉ nhánh này sai. Đây là lý do
> worker "gặm vài file rồi đứng ở file ảnh đầu tiên".

> **Siết tải nền + dọn log (Bước 3 hoàn thiện).** (1) Nâng Resource Guard 500→1000MB —
> worker nhường sớm hơn, không để macOS nén/swap trên 8GB. (2) Nới nhịp 400ms→1000ms/file
> (~1 file/giây tối đa) → không tranh CPU/RAM khi bạn đang dùng máy. (embed_passages đã tự
> batch nội bộ ở mức 8 nên đỉnh RAM inference bị giới hạn sẵn — không cần batch thêm.) (3)
> Gỡ toàn bộ log debug `[worker-rs]`/`[worker]` (giữ 2 dòng console.error cho lỗi thật).
> Worker vẫn: 1 file/lần, pause khi chat (aiBusy) / RAM thấp / user tạm dừng, crash-safe.

> **Fix gỡ thư mục + dẹp spam panic PDF.** (1) Gỡ thư mục theo dõi trước chỉ ngừng quét mới,
> nhưng file đã `discovered` của nó vẫn ở hàng đợi → worker vẫn index. Nay `remove_watch_root`
> xóa luôn file chưa-index-nội-dung (discovered/skipped_large/needs_ocr/indexing) của thư mục
> đó (trừ file thuộc phiên). (2) Thêm `purge_orphan_discovered` chạy mỗi lần scan: tự dọn
> file queued thuộc thư mục KHÔNG còn theo dõi (tự sửa trường hợp đã gỡ folder bằng bản cũ;
> file thêm trực tiếp index_root=NULL không bị đụng). (3) Panic hook im lặng cho panic từ
> pdf-extract (Identity-H/DeviceN/ObjectNotFound…) — đã cô lập + skip file, nay không spam
> stderr nữa. Panic khác vẫn in bình thường.

> **Fix chat tổng đoán nhầm "tìm" thay vì "hỏi AI".** Trước: chỉ dùng AI khi câu khớp mẫu
> câu hỏi (có "?", từ để hỏi, hoặc động từ tóm tắt/so sánh…). Cụm chủ đề như "kiến trúc
> Ghostwriter" (thiếu "là gì") → wantsAI=false → chạy tìm-thường không AI. Nay ĐẢO default:
> khi có Ollama, mặc định dùng AI cho MỌI câu, chỉ tìm-thường khi rõ là tra tên file (1 từ
> khóa, hoặc có đuôi .pdf/.docx…). Thêm looksLikeLookup() hẹp để nhận diện tra-tên thuần.

> **Cải thiện retrieval keyword (tìm "Kyushu" trong IGP).** File IGP có "kyushu" trong nội
> dung (email kyushu-u.ac.jp) + đã indexed, nhưng tìm "ứng tuyển Kyushu" trượt vì: (1) truy
> vấn FTS bị loãng bởi từ phổ biến ("tìm/tôi/file/về/trường" OR-join khớp mọi chunk, đè từ
> hiếm "kyushu"); (2) exact-match không khớp "Kyushuu"(gõ) vs "kyushu"(file). Sửa build_fts_query:
> lọc stopword VN/EN (bỏ tìm/tôi/file/về/của/the/for...) để từ có nghĩa nổi lên + thêm prefix
> match ("term"*) cho khớp một phần. Verify: "tìm tôi file về ứng tuyển trường Kyushu" →
> `"ứng"* OR "tuyển"* OR "kyushu"*`. Lưu ý: typo Kyushuu vs kyushu vẫn cần gõ đúng.

> **Relevance floor — giảm file rác trong kết quả.** searchAll trả top-N gồm cả match yếu →
> danh sách dài lẫn file không liên quan. Thêm ngưỡng: bỏ hit có điểm <35% điểm cao nhất
> (giữ hit đầu). Kết quả tập trung vào doc thật sự liên quan + cho LLM context sạch hơn
> (giảm hallucination). Áp cho cả tìm-file lẫn chat. Lưu ý: model nhỏ vẫn có thể lọt 1-2 file
> biên; sạch tuyệt đối cần reranker (Tier server).

> **Reconciliation (thay Watcher realtime — an toàn, không cần crate mới).** Vì sandbox
> không build được Tauri đầy đủ, dùng reconciliation định kỳ thay `notify` (giá trị ~90%,
> rủi ro thấp; realtime để sau). (1) status `missing`: file xóa trên đĩa → mark 'missing',
> GIỮ chunks/embedding/facts/summary; ẩn khỏi search (retrieve_scored + filename search bỏ
> doc missing). (2) Khôi phục: file quay lại đúng path → nếu size+mtime khớp → về 'indexed'
> KHÔNG re-index; nếu đổi → 'discovered' (worker re-index). (3) mark_missing_absent: mỗi lần
> scan, doc 'indexed' dưới watched-root mà path không còn → 'missing'. (4) Timer 60s
> (startReconcile) re-scan định kỳ khi app mở → bắt file mới + phát hiện xóa (debounce copy
> dở qua chính chu kỳ scan + size ổn định). Cleanup UI (xóa hẳn missing/failed) để sau.

> **Cleanup UI — "Dọn dữ liệu index".** Khu Cài đặt xóa vĩnh viễn dữ liệu index thừa, 3 nhóm:
> Mồ côi (indexed nhưng thư mục không còn theo dõi & không thuộc phiên), Lỗi (file không đọc
> được), Đã mất (missing — mặc định giữ, chỉ xóa khi user chủ động). Mỗi nhóm: số + nút Xóa
> + xác nhận 2 bước (nút đỏ "Xóa hẳn"). TUYỆT ĐỐI không đụng file thuộc session_documents
> (kiểm ở mọi truy vấn). Purge sạch: chunks+vec+fts+facts+summaries+row. Không có nút "xóa
> tất cả" (tránh tai nạn). Backend cleanup_counts + cleanup_purge(kind). Verify SQLite: chỉ
> xóa orphan thật, giữ file phiên/missing/watched; failed nhắm đúng file không-phiên.

> **FIX AN TOÀN: bỏ xóa ngầm (silent data loss).** `purge_orphan_discovered` chạy tự động
> mỗi scan xóa file discovered/needs_ocr/skipped_large thuộc thư mục không-watched. Khi
> watch_roots TRỐNG → coi mọi file là orphan → tự xóa ngầm (user không bấm gì mà mất data —
> quan sát: failed 15→1, needs_ocr 7→3). Đã GỠ auto-purge khỏi scan: dọn dữ liệu giờ CHỈ
> qua Cleanup UI (user chủ động). Gỡ thư mục cụ thể vẫn dọn queue của đúng nó (hành động có
> chủ đích). mark_missing_absent an toàn khi watch_roots trống (không đụng gì). Đổi nhãn
> "Mồ côi" → "Không còn nguồn" (chuyên nghiệp hơn).

> **Voice-to-text (nút micro, Web Speech API).** Nút micro cạnh ô nhập Home → nói để nhập
> câu hỏi (lang vi-VN). Feature-detect: nếu webview không hỗ trợ SpeechRecognition (WKWebView
> macOS thường không có), báo rõ + gợi ý dùng Đọc chính tả của macOS thay vì hỏng im. Thêm
> Info.plist (NSMicrophoneUsageDescription) cho quyền micro. Lưu ý: khả năng chạy phụ thuộc
> webview + có thể cần mạng (Web Speech route qua dịch vụ HĐH). Offline thật (Whisper local)
> để sau nếu cần. CleanerView (trash bug + thêm tính năng) tách task riêng.

> **FIX GẤP: nút micro làm crash app.** Web Speech API trong WKWebView (macOS) gây HARD
> CRASH native (không bắt được bằng try/catch JS) khi truy cập micro thiếu khai báo/hỗ trợ.
> Gỡ hẳn Web Speech khỏi nút micro. Nút giờ chỉ HIỆN HƯỚNG DẪN dùng Đọc chính tả của macOS
> (Cài đặt → Bàn phím → Đọc chính tả, Control 2 lần trong ô nhập) — an toàn tuyệt đối, không
> đụng micro ở tầng webview. Voice offline thật (Whisper local) để sau nếu cần.

> **Topic Sort — Sắp xếp theo chủ đề (Kiểu A: tự gom cụm, chỉ ảo).** Mục "Chủ đề" ở sidebar.
> App tự nhóm tài liệu ĐÃ content-index theo nội dung, dùng embedding mức tài liệu
> (doc_summaries_vec) — KHÔNG re-index, KHÔNG duplicate doc/chunk/vector. Thuật toán:
> agglomerative theo cosine (PRIMARY=0.62 seed, JOIN=0.50 đa nhãn), nhãn extractive từ tên
> file + tóm tắt (từ khóa nổi bật, offline). Bảng topics + topic_documents (view layer,
> mapping doc_id↔topic_id, CASCADE). An toàn: chỉ cluster status='indexed'
> (discovered/missing/failed loại); doc thuộc nhiều topic OK; xóa topic view không đụng file
> thật (chỉ xóa mapping); re-cluster idempotent (xóa cũ trước → không nhân đôi). KHÔNG di
> chuyển/đổi tên file trên đĩa. Verify: 8/8 test clustering pass (clustertest). Commands
> rebuild_topics + topic_view; UI TopicsView (thẻ nhóm + emoji + file list → mở Finder).

> **FIX Topic Sort dồn 1 nhóm — mean-centering.** E5 gán mọi tài liệu một hướng chung lớn
> ("văn bản tiếng Việt") → cosine đều cao (~0.65+) → dồn hết 108 file vào 1 cụm. Sửa: TRỪ
> vector trung bình (mean_center) trước khi cluster → khử nền chung, chỉ còn tín hiệu chủ đề
> → cosine cùng-topic cao, khác-topic thấp/âm → tách được. Verify: trước center cos(du học,
> nhà đất)=0.654 (dồn); sau center=-0.682 (tách) → đúng 3 cụm. Hạ ngưỡng cho vector đã center
> (PRIMARY 0.62→0.30, JOIN 0.50→0.20). "Phân nhóm lại" giờ tạo nhiều nhóm (trước ra 1 nên
> tưởng không chạy). [Sắp xếp thật ra Finder + undo = task riêng, làm sau.]

> **Topic Sort — Sắp xếp thật ra Finder (chọn folder → duyệt → move + undo).** Khu mới trong
> "Chủ đề". Luồng: (1) Chọn thư mục; (2) app phân nhóm CHỈ file indexed trong folder đó
> (mean-center + cluster), mỗi file gán 1 chủ đề MẠNH NHẤT (đa nhãn → 1 chỗ trên đĩa); (3)
> preview "file → thư mục con" (tên THUẦN không dấu qua strip_accents); (4) Duyệt → tạo thư
> mục con + DI CHUYỂN file thật (rename); (5) Undo trả về vị trí cũ. An toàn: KHÔNG đè
> (thêm " (2)"), chỉ đụng file trong scope (canonicalize + starts_with root), ghi
> .asoka-sort-undo.json để hoàn tác. Verify: movetest (move/undo/no-overwrite pass). Commands
> propose_folder_sort/apply_folder_sort/undo_folder_sort/has_sort_undo.

> **Topic Sort — nhãn đẹp qua Ollama (C1) + siết ngưỡng.** Nhãn extractive ra từ cụt vô
> nghĩa ("Chieu"/"Dung"). Sửa: sau khi cluster, nếu Ollama bật → đặt tên nhóm 2-4 từ grounded
> theo tên file + tóm tắt (llm::label_topic, qua C1); lỗi/tắt Ollama → giữ nhãn extractive
> (không chặn). Siết ngưỡng PRIMARY 0.30→0.42, JOIN 0.20→0.30 (nhóm "Dung" ôm 18 file đủ loại
> → tách chính xác hơn). Áp cho cả topic view lẫn folder sort. Folder-sort giữ nhãn thuần
> không dấu (hợp tên thư mục). rebuild_topics giờ lâu hơn (gọi Ollama/nhóm) — nút hiện "Đang
> phân tích…".

> **Bỏ nhóm ảo "Phân nhóm lại" — chỉ giữ Sắp xếp thật ra Finder.** Theo yêu cầu: gỡ nút
> "Phân nhóm lại" + toàn bộ khối nhóm ảo (topic view) khỏi UI. Trang "Chủ đề" giờ chỉ còn 1
> luồng: chọn thư mục → phân tích & đề xuất → duyệt → sắp xếp thật + undo. Dọn code/CSS/import
> chết (groups/load/recluster/emojiFor/topicView). Sửa mô tả khớp. Backend rebuild_topics/
> topic_view/label_topic vẫn còn nhưng UI không gọi (giữ lại phòng khi cần). GỠ mock DEV nguy
> hiểm ở pickFolder (top-of-function → kích hoạt trong tauri dev, ép trả Downloads); các mock
> còn lại đều trong catch (chỉ preview trình duyệt).

> **Bước 1 (Index status) + Bước 2 (Ollama đặt tên folder-sort).** (1) Banner trạng thái ở
> trang Chủ đề: "Đang lập chỉ mục nền: còn N file (đã xong M). Kết quả sắp xếp đầy đủ hơn khi
> xong." — poll 5s, ẩn khi pending=0. Command index_progress (indexed/pending). Giải quyết
> "báo khách đợi embedding". (2) folder-sort giờ đặt tên thư mục qua Ollama (C1) khi bật:
> gom theo cụm extractive → llm::label_topic đặt tên có nghĩa → ascii_folder_name bỏ dấu +
> tối đa 4 từ (vd "Hồ sơ visa Nhật"→"Ho so visa Nhat") thay "Chieu". Ollama tắt → giữ nhãn
> thuần cũ. label_topic nhận context = tên file (sau này chèn thêm user profile để ưu tiên
> theo nghề — chừa chỗ, không sửa lõi). [Bước 3 Onboarding + profile→server = task riêng.]

> **Phần A: Giữ trạng thái qua chuyển tab.** Chuyển tab hủy/tạo lại component → mất state cục
> bộ. Sửa: đưa state ra store toàn cục (sống độc lập component). (1) Home chat tổng: homeTurns
> + homeInput (stores/homechat.ts) → chuyển tab quay lại vẫn thấy hội thoại + gõ tiếp =
> tiếp tục, không reset trắng; tid đồng bộ max id khi mount (tránh trùng key). (2) Chủ đề:
> sortFolder/proposal/proposing/applying/canUndo/sortMsg (stores/topicsort.ts) → quay lại
> thấy nguyên preview/đang phân tích. Chỉ frontend. [Phần B: Chủ đề nhiều-folder-box + nút
> Duyệt/Sắp xếp lại từng sector = task riêng sau.]

> **Phần B: Chủ đề nhiều folder-box.** Viết lại TopicsView + store thành MẢNG box độc lập
> (stores/topicsort.ts: SortBox{id,folder,proposal,proposing,applying,canUndo,msg} + sortBoxes
> writable). "+ Thêm thư mục" → tạo box mới, tự phân tích. Mỗi box: tên folder + "Sắp xếp lại"
> (phân tích lại) + ✕ gỡ (chỉ bỏ khỏi UI, không đụng file) + preview nhóm + "Duyệt & sắp xếp"
> + "Hoàn tác" RIÊNG. Thêm nhiều folder cùng lúc, mỗi box thao tác độc lập trong folder của nó
> (backend guard scope). Không trùng folder. Backend KHÔNG đổi (dùng lại propose/apply/undo/
> hasSortUndo per-box). Giữ qua chuyển tab (store). Verify svelte-check + screenshot 2 box.

> **B1: Hồ sơ người dùng + custom AI (Profile Service).** Kiến trúc sẵn sàng server, chưa nối.
> profile.rs = Profile Service: UserProfile{display_name,occupation,purpose,language,answer_style}
> + load_profile/save_profile qua 2 provider — LocalCacheProvider (SQLite meta, làm ngay) +
> ServerProvider (STUB fetch/push, chừa cho backend). load = server-source-of-truth khi có,
> else local cache. Commands get_profile/set_profile. UI "Hồ sơ của bạn" trong Cài đặt (5
> field, lưu cục bộ). DÙNG THẬT: to_prompt_context() chèn nghề+mục đích+style vào prompt Ollama
> (machine_answer + ollama_answer) → AI trả lời hợp người dùng + đúng style. Profile ≠ Memory
> (B1 chỉ Profile+Preferences). B2 onboarding sau chỉ gọi lại Profile Service, không viết mới.

> **B2: Onboarding wizard (vào app ngay + index nền).** Tái dùng Profile Service (B1) +
> watched folders — KHÔNG viết hệ thống mới. Cờ meta "onboarded" (is_onboarded/set_onboarded;
> set chỉ ghi cờ, KHÔNG đụng index/embedding/session/file). Wizard 3 bước (Onboarding.svelte):
> (1) Chào, (2) Hồ sơ nhanh (occupation/purpose/style → setProfile), (3) Chọn thư mục
> (suggestedWatchRoots Desktop/Documents/Downloads, bỏ chọn được, + thêm folder) → finish:
> setProfile + addWatchRoot các mục chọn + setOnboarded + runScan + startWorker → VÀO APP NGAY,
> index chạy nền (banner trạng thái đã có). Skip cũng setOnboarded. App.svelte onMount:
> isOnboarded()→false thì showOnboarding. "Thiết lập lại trợ lý" trong Cài đặt: showOnboarding
> lại — cập nhật profile + chọn lại watch roots + trigger scan, KHÔNG reset Global Index. Không
> index Pictures/Movies mặc định.

> **B2 v2: Onboarding FULL-SCREEN 4 bước + tải model có tiến trình.** Đổi từ popup → trang đầy
> (ob-full position:fixed nền đặc, app ẩn hẳn). Bỏ bước chọn thư mục (user thêm sau trong Cài
> đặt/Chủ đề). Bước: (1) Chào, (2) Hồ sơ [bỏ qua được], (3) Thiết lập AI & công cụ — GIẢI THÍCH
> Ollama/OCR là gì + tại sao nên cài, badge trạng thái, Ollama chưa cài→link tải + hướng dẫn;
> đã chạy chưa có model→nút "Tải qwen2.5:3b" HIỆN TIẾN TRÌNH (ollamaPull + onOllamaPullProgress,
> %/MB), OCR→hướng dẫn brew; tất cả BỎ QUA được (phương án A, app chạy không cần), (4) trang
> "Đang chuẩn bị" (spinner, nạp model ~1.8s) → vào app + index nền. finish=setProfile+
> setOnboarded+runScan+startWorker. Tái dùng ollamaPull/ocrStatus/ollamaBinaryStatus, không mới.

> **CleanerView fix: trash báo lỗi (bug "xoá không vào thùng rác").** move_to_trash CŨ nuốt lỗi
> (.is_ok()→đếm) + frontend xóa khỏi UI BẤT KỂ có vào thùng rác thật không → file biến mất khỏi
> danh sách nhưng vẫn trên đĩa. Sửa: move_to_trash trả TrashResult{moved[],failed[{path,error}]}.
> Frontend CHỈ xóa khỏi UI các file THẬT SỰ đã vào thùng rác (result.moved), hiện thông báo
> thành công/thất bại kèm lý do (thường = macOS Full Disk Access chưa cấp) + link mở thẳng
> System Settings → Full Disk Access (x-apple.systempreferences deep-link).

> **CleanerView +4 tính năng.** (1) File tạm & rác: JUNK_RE match .DS_Store/~$/.tmp/Thumbs.db/
> .crdownload... — pre-select sẵn (an toàn), scan giờ INCLUDE dotfile (trước bỏ qua nên .DS_Store
> vô hình); (2) File cũ: mtime >1 năm (thêm mtime vào FileMeta + scan_files_deep + spotlight
> constructor); (3) Nhóm theo loại: kindOf → docs/sheets/slides/images/videos/audio/archives/
> other, gom + tổng size; (4) Xem trước: bấm row → ảnh preview inline (convertFileSrc) hoặc nút
> mở Finder. Tất cả qua Thùng rác (bug trash đã fix). scan_files_deep: skip hidden DIRS khỏi đệ
> quy nhưng include file rác; cap 20000.

> **CleanerView: view "Nhóm theo loại" → accordion.** Trước xổ hết 158 file tràn màn hình. Giờ
> mỗi loại = header bấm được (chevron ▸/▾ + tên loại + số file · dung lượng), mặc định THU GỌN;
> bấm mới xổ file. expandedType per-kind. Cap 200 file/nhóm khi xổ (+ "…còn N file nữa").

> **Mức A: đóng gói .dmg chưa ký (gửi tester).** scripts/build-dmg.sh: prepare-bundle (chép
> model) → npm install → npm run tauri build → .dmg ở src-tauri/target/release/bundle/dmg/.
> HUONG-DAN-CAI-DAT.md cho người nhận: kéo vào Applications, lần đầu CHUỘT PHẢI→Mở (Gatekeeper),
> xattr -cr nếu "app hỏng", cấp Full Disk Access, tuỳ chọn Ollama/Tesseract. Chưa ký (chưa có
> Apple Developer $99) → tester phải mở thủ công. Build release CHỈ chạy trên máy Mac thật.

> **Chat tổng thành hội thoại có trí nhớ (router-controlled grounding).** Router heuristic phân
> loại mỗi câu TRƯỚC, quyết định evidence — LLM chỉ tổng hợp: classify(q)→"continuation" (câu
> nối tiếp: CONT_START/CONT_REF regex hoặc ≤3 từ, CÓ lastEvidence) reuse evidence gần nhất
> KHÔNG search lại; else NEW_QUERY/NEW_TOPIC→searchAll(Global Index) tìm evidence mới +
> lastEvidence.set(). Gửi kèm history (6 lượt ~3 exchanges, buildHistory) vào llm::answer
> (thêm param history + ollama_answer command + bridge, Option<String>). Grounding GIỮ NGUYÊN:
> history chỉ để hiểu câu hỏi, prompt ghi rõ "KHÔNG phải nguồn"; answer vẫn chỉ từ contexts,
> rỗng→"không tìm thấy". lastEvidence trong homechat store (giữ qua tab). Heuristic (nhẹ cho
> 8GB/3B) — nâng cấp LLM-classify sau nếu đoán sai nhiều.

> **LLM: num_ctx=4096 cho answer.** Prompt của answer giờ dài (history + tới 8 evidence +
> profile) → Ollama default ~2048 token sẽ cắt cụt, mất evidence cuối → grounded kém. Đặt
> num_ctx=4096 (đủ trên 8GB) chỉ cho answer. Temperature giữ nguyên (đã hợp lý per-task:
> answer/summarize/compare/label thấp, rewrite/suggest cao). Không expose temp cho user (giữ
> grounding).

> **FIX: chat bịa + trôi ngôn ngữ (Indonesia).** 3 lỗi cộng dồn khi hỏi "tìm tôi file...": (1)
> ROUTER — "tìm/find + file/tài liệu" giờ nhận là LOOKUP → hiện danh sách file, KHÔNG gọi AI
> (looksLikeLookup thêm luật). (2) GROUNDING thủng — model 3B nhả kiến thức ngoài (NARIC/TOEFL)
> dù có evidence: siết prompt — quy tắc grounding lên đầu, cấm kiến thức ngoài/suy đoán, không
> evidence→"không tìm thấy" rồi DỪNG. (3) NGÔN NGỮ — qwen nhả tiếng Indonesia: thêm QUY TẮC #1
> khoá ngôn ngữ (đúng ngôn ngữ câu hỏi VN/EN, cấm Indonesia/Mã Lai/Trung/Nhật). Lưu ý escape:
> sửa \\" (2 backslash, hỏng string Rust) → \" (1 backslash).

> **FIX: tìm file sai (tờ khai thuế lọt vào query "đại học Nhật").** RRF fuse vector+keyword
> TRỌNG SỐ BẰNG NHAU → keyword khớp từ chung ("hồ sơ"/"nộp") đẩy tài liệu vô quan (tờ khai thuế
> sddpnn) lên hạng cao. Sửa retrieve_scored: VEC_W=1.0 > KW_W=0.5 (ưu tiên ngữ nghĩa) + boost
> ×1.5 cho doc khớp CẢ vector VÀ keyword (tín hiệu liên quan thật). Frontend file-lookup cap top
> 10. Đây là cải thiện precision cho local hybrid search; trần thật vẫn ở reranker/server tier.

> **Onboarding v3: gộp Hồ sơ + Thư mục (bước ②) + Cấu hình đề xuất (bước ③) + scan sớm.** Bước
> ② "Thiết lập trợ lý" 1 trang: Hồ sơ (nghề/mục đích/style) + Chọn thư mục (suggestedWatchRoots
> Documents/Desktop/Downloads tick sẵn + thêm folder). "Tiếp tục" (continueFromProfile) =
> setProfile + addWatchRoot các mục + runScan+startWorker NGAY → scan chạy nền trong lúc user
> xem bước ③ (nhanh hơn cho 8GB). Bước ③ thêm card "Cấu hình đề xuất cho máy" (capability:
> RAM/Ollama/suggested_model/OCR) + nút "Dùng cấu hình đề xuất" → thẳng tới bước ④ (người phổ
> thông khỏi tự chọn); vẫn giữ chi tiết Ollama/OCR + tải model bên dưới. goPreparing chỉ
> setOnboarded (folder/scan đã làm ở ②). "Thư mục theo dõi" trong Cài đặt GIỮ NGUYÊN (quản lý
> đầy đủ: thêm/bỏ/trạng thái/tạm dừng/reconciliation). Flow: Chào→Hồ sơ+Thư mục→AI&Công cụ→Vào app.

> **FIX gỡ folder vẫn index + tiến trình từng thư mục.** (1) BUG: next_discovered chọn BẤT KỲ
> file status='discovered' → gỡ folder xong worker vẫn index file sót của folder đó (do timing
> scan/reconcile). Sửa: next_discovered thêm điều kiện index_root IN watch_roots OR id IN
> session_documents → chỉ index folder còn theo dõi (hoặc session). (2) UI: thay banner "còn N
> file" chung bằng THANH TIẾN TRÌNH TỪNG THƯ MỤC. Backend: store::watch_root_progress → (path,
> done,total) per root (done=không pending); command watch_root_progress + RootProgressDto;
> bridge watchRootProgress + RootProgress. SettingsView: poll 3s (rootProg map), mỗi watch root
> hiện wbar (done/total, %), đầy=màu nhạt "đã xong", total=0="đang quét". i18n watch.scanning/
> rootDone/rootProg VN+EN.

> **FIX onboarding bước ③④: nút cấu hình không chạy + trang cấu hình có tiến trình thật.** Vấn
> đề: (a) nút tải model rời lỗi trên máy user (không tự cài xong), (b) "Dùng cấu hình đề xuất"
> bấm không phản hồi, (c) muốn trang cấu hình tiến trình thật. Sửa: BỎ nút tải model rời + nút
> "Bắt đầu dùng"; "Dùng cấu hình đề xuất" giờ gọi runConfig() → trang ④ REAL: (1) Chuẩn bị mô
> hình AI — nếu Ollama chạy & chưa có model thì pull qwen2.5:3b với progress %/MB (onOllamaPull
> Progress), có model sẵn→"đã sẵn sàng", không Ollama→"bỏ qua"; (2) Đọc tài liệu — poll
> indexProgress 1.5s, hiện "đã đọc N / còn M". App TỰ MỞ khi model xong (present/skip 4s,
> pulling→xong+1.6s); link "Vào app ngay (tải tiếp ở nền)" khi đang pull/lỗi. Card cfg luôn
> render (bỏ {#if capInfo}). Xóa pullModel/pulling/progress/pullErr/finishing + CSS thừa. Không
> tự cài được Ollama/Tesseract (giới hạn thật) — chỉ pull model qua Ollama đã cài. i18n cfgRun*/
> cfgTask*/cfgModel*/cfgFiles* VN+EN.

> **Asoka tự tải + cài Ollama (macOS) + tự tải model.** (Đính chính: app CÓ THỂ cài phần mềm
> hệ thống với xác nhận user.) llm::install_ollama_mac(app): curl tải Ollama-darwin.zip từ
> ollama.com (ureq không có TLS→dùng curl; poll size→progress) → ditto -xk giải nén (xử lý .app
> bundle/symlink/quyền chuẩn) → ditto copy Ollama.app vào ~/Applications (user-writable, KHÔNG
> cần admin) → open (chạy server) → poll localhost:11434 tới 40s. Emit ollama-install-progress
> {stage:downloading/extracting/installing/starting/done/error, completed_mb, total_mb}. Command
> install_ollama (#[cfg macos]; stub OS khác báo lỗi). Bridge installOllama + onOllamaInstall
> Progress + InstallProgress. Onboarding runConfig: nếu ollamaBinaryStatus=false → confirm() →
> installOllama (task "Cài đặt Ollama" với progress) → re-check → pull model phù hợp
> (suggested_model). Bỏ link tải thủ công (giữ dự phòng). Verify: standalone insttest crate
> compile OK (curl/ditto/open/fs/poll). CHƯA TEST download/install thật — chỉ máy Mac user chạy
> được; nhiều khả năng cần chỉnh (URL zip, quyền, Gatekeeper). curl không set quarantine→open
> không bị Gatekeeper chặn (thuận lợi).

> **Đổi hướng: Asoka tự lấy Ollama RUNTIME/CLI chạy nền (không cài GUI, user không thấy Ollama).**
> Thay install .app→/Applications bằng: setup_ollama_runtime (macOS): curl tải Ollama-darwin.zip
> → ditto giải nén → ditto copy Ollama.app vào APP-DATA/ollama-runtime (KHÔNG vào /Applications,
> không GUI) → tìm binary CLI (ollama_runtime_binary: Contents/Resources/ollama hoặc MacOS/ hoặc
> recursive find) → spawn `<bin> serve` DETACHED (stdio null) → poll localhost:11434 40s. Nếu
> server đã chạy (user có Ollama) hoặc runtime đã setup → chỉ start. start_ollama_runtime: launch
> lại runtime nền nếu đã setup mà server down. App.svelte onMount gọi startOllamaRuntime (tự chạy
> nền mỗi lần mở app, user không thấy). Onboarding runConfig: !ollamaBinaryStatus → confirm
> "thiết lập AI" → setupOllamaRuntime (task "Thiết lập AI" progress) → pull model. i18n reworded
> ẩn "Ollama"→"AI". Giấy phép: Ollama MIT, TẢI LÚC CHẠY từ nguồn chính thức (không bundle binary)
> = an toàn nhất. Bridge setupOllamaRuntime/startOllamaRuntime. Verify: rttest crate compile OK.
> CHƯA TEST tải/chạy thật — chỉ máy Mac user; khả năng cần chỉnh path binary trong .app + spawn.

> **Asoka tự chạy `ollama serve` cho MỌI Ollama có sẵn (khách không phải mở Terminal).** Vấn đề:
> khách đã cài Ollama nhưng server chưa chạy → trước đây Asoka chỉ tự chạy runtime do nó tải, nên
> khách phải tự `ollama serve`. Sửa: find_any_ollama_binary(app) tìm binary theo thứ tự: (1)
> managed runtime app-data, (2) which ollama (PATH + homebrew/local qua tool_command), (3) vị trí
> phổ biến: /opt/homebrew/bin, /usr/local/bin, /Applications/Ollama.app/Contents/{Resources,MacOS}
> /ollama, ~/Applications/... start_ollama_runtime + setup_ollama_runtime dùng find_any → nếu đã
> có Ollama (GUI/CLI) chỉ spawn serve (KHÔNG tải). App.svelte onMount startOllamaRuntime (tự chạy
> serve mỗi lần mở nếu server down). runConfig: running? → nếu chưa: installed(binary có)→start
> im lặng KHÔNG hỏi tải; chưa cài→confirm rồi tải. Verify fatest crate compile OK.

> **Windows slice 1: nền tảng cross-platform.** (1) store::propose_folder_sort prefix match:
> normalize \\→/ cho cả path folder + doc → Topic Sort scope đúng trên Windows (trước dùng '/'
> cứng). (2) tool_command: chỉ munge PATH kiểu Unix (:) trên #[cfg macos]; Windows/Linux giữ
> PATH mặc định (Windows dùng ; — munge Unix sẽ hỏng). (3) system_ram_gb: thêm #[cfg windows]
> dùng PowerShell Get-CimInstance Win32_ComputerSystem.TotalPhysicalMemory (tránh wmic deprecated);
> Linux branch đổi thành cfg(all(not mac, not win)). available_ram_mb đã None trên non-mac (ok).
> Verify: cptest crate test under() cho / và \\ PASS. Compile Windows chưa test (không có Cargo
> Windows trong sandbox) — cần build trên máy Win. Còn lại cho Windows: tìm toàn máy (mdfind),
> tự cài Ollama Windows, ẩn FDA deep-link.

> **Windows port đầy đủ (slice 2-4).** Rewrite khối Ollama runtime cross-platform:
> - Helpers cfg(any(macos,windows)): walk_for, spawn_and_wait_serve (Windows +CREATE_NO_WINDOW|
>   DETACHED_PROCESS ẩn console), ollama_runtime_binary (win: ollama.exe), find_any_ollama_binary
>   (win: `where ollama` +CREATE_NO_WINDOW, %LOCALAPPDATA%\Programs\Ollama, %ProgramFiles%\Ollama),
>   curl_content_length_mb + curl_download (dùng chung, win +CREATE_NO_WINDOW).
> - extract_zip (cfg windows) dùng zip crate (ollama-windows-amd64.zip = flat exe+dll, không
>   symlink). setup_ollama_runtime: macos (ditto+.app) / windows (curl+zip crate+ollama.exe) /
>   linux stub. start_ollama_runtime any(macos,windows). Linux stub cfg(all(not mac,not win)).
> - os_platform command (macos/windows/linux) → frontend. CleanerView ẩn nút FDA nếu !isMac.
> - Whole-machine search: mdfind fail trên Win → fallback walk_filename_search (home_dir()
>   cross-platform) — degrade an toàn. available_ram_mb None trên Win (Resource Guard dựa pacing).
> - Scripts: prepare-bundle.ps1 (copy model từ %APPDATA%\<id>\models → resources), build-windows.ps1
>   (nsis .exe). HUONG-DAN-CAI-DAT-WINDOWS.md (SmartScreen "Run anyway", WebView2, tự cài AI).
> - tauri.conf targets [nsis,dmg] (Tauri tự skip target không hợp OS), icon.ico hợp lệ (6 icons).
> Verify: braces OK, svelte-check/vite OK, ziptest crate (zip+curl API) compile OK, cptest
> (prefix / và \\) PASS, không có API unix/mac-only. CHƯA compile-test Windows thật (sandbox
> Linux không có MSVC target) — cần build trên máy Win, khả năng cần chỉnh path binary/serve.

> **Tắt app → tắt Ollama server Asoka tự bật (mac + win).** AppState +ollama_child:
> Mutex<Option<Child>>. spawn_and_wait_serve(app,bin) lưu Child đã spawn vào state (chỉ khi Asoka
> tự bật; nếu Ollama đã chạy sẵn của user thì không spawn → child=None → KHÔNG kill). Đổi
> .run(ctx) → .build(ctx).expect().run(|app,event| ...): RunEvent::Exit → take child → windows:
> taskkill /PID /T /F (kill cả tree serve+runner, CREATE_NO_WINDOW); non-windows: child.kill().
> try_state (Manager). spawn_and_wait_serve signature +app: 5 call sites updated. Verify braces
> OK, svelte-check OK. Pattern build().run(closure)+RunEvent::Exit chuẩn Tauri v2 (chưa compile-
> test thật).

> **Windows port ĐẦY ĐỦ (rà kỹ để gửi user).** Phát hiện: Windows Ollama runtime ĐÃ có từ trước
> (setup_ollama_runtime win: tải ollama-windows-amd64.zip→extract_zip→ollama.exe serve; find win:
> where + %LOCALAPPDATA%\Programs\Ollama + %ProgramFiles%\Ollama; spawn CREATE_NO_WINDOW|DETACHED;
> exit handler taskkill /T /F chỉ tắt server Asoka chạy; ollama_child trong AppState). Slice này
> thêm/verify: (1) tauri.conf bundle.windows: webviewInstallMode downloadBootstrapper silent +
> nsis installMode currentUser (không cần admin, unsigned-friendly). (2) VERIFY extract_zip bằng
> ziptest crate với zip thật (ollama.exe+lib/ giữ cấu trúc) PASS. (3) check_disk_access
> cross-platform→PermissionBanner tự ẩn Windows. (4) walk_filename_search home_dir cross-platform
> (search toàn máy degrade OK). Đã có: os_platform/osPlatform, CleanerView FDA isMac-gated,
> scripts prepare-bundle.ps1+build-windows.ps1, HUONG-DAN-CAI-DAT-WINDOWS.md. CHƯA compile-test
> MSVC (sandbox Linux) — user build máy Win. Windows-cfg code review OK, API chuẩn.

> **Đổi model AI mặc định (tier 8GB): qwen2.5:3b → qwen3:4b.** Theo yêu cầu người dùng sau khi
> tìm hiểu qwen3.5:4b (đa phương thức, nặng hơn, có thinking-mode làm chậm) vs qwen3:4b (chỉ văn
> bản, nhẹ ~2.5GB, thế hệ mới hơn qwen2.5, phù hợp Asoka vì OCR đã xử lý ảnh riêng — không cần
> model hiểu ảnh). Đổi ở: Onboarding.svelte RECOMMENDED_MODEL, OllamaSetup.svelte MODELS[8GB tier]
> + recommendedId fallback, settings.ts PREFERRED (thêm qwen3:4b lên đầu, giữ qwen2.5:3b/1.5b làm
> fallback cho máy đã có sẵn), bridge.ts DEV mocks, lib.rs suggest_model() nhánh 8-16GB. Tier <8GB
> (qwen2.5:1.5b) và ≥16GB (qwen2.5:7b) GIỮ NGUYÊN — chỉ đổi tier chính (8GB, máy tham chiếu M1
> 8GB). Người dùng cũ đã pull qwen2.5:3b vẫn dùng được (trong fallback list), máy mới sẽ tải
> qwen3:4b thay thế.

> **FIX: app không mở được trên Mac Intel.** Nguyên nhân: build .dmg trên máy M1 mặc định chỉ ra
> binary aarch64-apple-darwin — KHÔNG chạy được trên Intel (khác kiến trúc CPU hoàn toàn, không
> phải lỗi quyền/Gatekeeper; Rosetta chỉ dịch Intel→ARM, không dịch chiều ngược). 2 giải pháp:
> (1) scripts/build-dmg.sh sửa dùng `tauri build --target universal-apple-darwin` (gộp 2 kiến
> trúc bằng lipo) — NHƯNG rủi ro chưa test: fastembed/ort tải ONNX Runtime dylib riêng theo target
> lúc build, quá trình lipo-merge dylib đó chưa verify được. (2) KHUYẾN NGHỊ: thêm .github/
> workflows/build-macos.yml build native trên CẢ 2 runner thật (macos-14=Apple Silicon, macos-13
> =Intel) → mỗi bản build 100% native, KHÔNG cần gộp, không rủi ro lipo. Output 2 artifact riêng:
> Asoka-macOS-apple-silicon + Asoka-macOS-intel. HUONG-DAN-CAI-DAT.md thêm mục "Chọn đúng bản cho
> máy" hướng dẫn xem Chip qua About This Mac. Verify: YAML hợp lệ, bash -n OK. Chưa build thật
> (cần chạy qua GitHub Actions để xác nhận).

> **Tối ưu Dọn dẹp + Sắp xếp (cleaner.rs) + đánh giá AI local.** Logic chuyển sang module Rust
> thuần `cleaner.rs` (không phụ thuộc Tauri, có 8 unit test). Dọn dẹp: trùng lặp xác nhận TỪNG
> BYTE (trước chỉ băm 64KB đầu/cuối → báo nhầm file cùng cỡ khác phần giữa) + chạy hết ứng viên
> trong Rust đa luồng (trước dừng ở 400 file, mỗi file 1 IPC); bỏ hard link; gợi ý bản giữ lại
> (tên gốc, ngoài Downloads, cũ nhất); chặn tick hết mọi bản của 1 nhóm; không vào Library/AppData/
> *.photoslibrary/*.app (tránh làm hỏng thư viện Ảnh); không theo symlink (hết lặp vô hạn); thêm
> "Thư mục rỗng", cảnh báo quét dở (trần 50k file) và thư mục được bảo vệ. Sắp xếp: thêm chế độ
> KHÔNG CẦN AI "Theo loại file"/"Theo tháng" cho mọi loại file, tự chuyển sang khi thư mục chưa
> index; đường đích do backend tính + làm sạch tên; SỬA Windows (canonicalize `\\?\` làm sắp xếp
> không chạy); nhật ký hoàn tác cộng dồn, hoàn tác không ghi đè & giữ mục thất bại để thử lại, xoá
> thư mục con rỗng; index cập nhật đường dẫn file đã di chuyển (không index lại). Lệnh mới:
> find_duplicates, propose_rule_sort; bỏ file_hash. Đánh giá & lộ trình tách module AI:
> DANH-GIA-AI-LOCAL.md. Verify: cargo test (cleaner) 8/8, cargo check toàn crate, svelte-check,
> vite build.

> **B1: Chế độ Lite / Full (`appMode`).** Bước chào mừng của onboarding cho chọn "Gọn nhẹ — Dọn
> dẹp & Sắp xếp" hoặc "Đầy đủ — có trợ lý AI"; đổi lại được ở Cài đặt → Chế độ ứng dụng (lưu
> settings.json, cài đặt cũ mặc định Full). Lite: ẩn Phiên/Chat khỏi thanh điều hướng, KHÔNG chạy
> worker index nền/reconcile, KHÔNG khởi động hay dò Ollama (embedder vốn nạp lười nên không tốn
> RAM), Chủ đề chỉ còn "Theo loại file"/"Theo tháng", Cài đặt ẩn hồ sơ/AI/thư mục theo dõi/dữ liệu
> index/năng lực máy/OCR. Đổi chế độ có hiệu lực ngay (dừng/khởi động dịch vụ). Sửa luôn khoảng cách
> giữa các khối trong Cài đặt (trước dính sát nhau). Verify: svelte-check, vite build, chạy thử
> trên trình duyệt bằng Playwright (thanh điều hướng ẩn "Phiên" khi bật Lite, không lỗi JS).

> **B3: Hai bản build Full / Lite.** `fastembed` (kéo ONNX Runtime) thành Cargo feature `ai`, bật
> mặc định. Bản Lite: `npm run tauri:build:lite` (= `tauri build --config src-tauri/tauri.lite.conf.json
> -- --no-default-features`), hoặc `bash scripts/build-dmg.sh --lite` / `.\scripts\build-windows.ps1 -Lite`.
> Lite thay `embed.rs` bằng `embed_lite.rs` (cùng API, luôn báo "không có AI"), không gói model 120MB,
> có productName/identifier riêng ("Personal Data Layer Lite", com.personaldatalayer.lite) nên cài song
> song với bản Full. Lệnh `build_flavor` → frontend khoá chế độ Lite (onboarding/Cài đặt không cho chọn
> Full). CI macOS/Windows build ma trận full × lite. Verify: cargo check cả 2 bản, svelte-check, build
> release Lite thật trên Linux qua đúng lệnh trên → `.deb` 5,2 MB (binary 11,8 MB), không ONNX/model.

> **B4: Dọn dẹp nâng cao (không cần AI, cả bản Lite).** (1) **Ảnh gần giống** (`similar.rs`): dHash
> 64-bit (thu 9×8 xám), gom nhóm theo ảnh đầu nhóm (không "nối chuỗi"), ngưỡng ≤5 bit; đa luồng,
> catch_unwind + giới hạn bộ nhớ khi giải mã; cache `phash-cache.json` theo (path,size,mtime) → quét
> lại tức thì. Ảnh nét nhất (nhiều pixel nhất) đứng đầu; KHÔNG chọn sẵn; ẩn bản đã nằm trong nhóm
> trùng từng byte; chặn chọn hết cả nhóm. Đo: ~66 ms/ảnh JPEG 12MP/luồng. HEIC/RAW chưa hỗ trợ. Thêm
> dependency `image` (jpeg/png/webp/gif/bmp/tiff; đã có sẵn trong cây phụ thuộc). (2) **Tự động sắp
> xếp** (`auto_sort_folder`, trang Chủ đề): quy tắc theo thư mục + loại/tháng, chạy lúc mở app và mỗi
> 15 phút; bỏ file đang tải (.crdownload/.part/…) và file sửa < 10 phút; ghi chung nhật ký hoàn tác;
> Hoàn tác thì tạm tắt quy tắc. (3) **Lịch sử thao tác** (`stores/activity.ts`, `activity.json`):
> xoá/sắp xếp/hoàn tác/tự động, xem ở nút "Lịch sử" trang Dọn dẹp. Verify: cargo test 12/12 (cleaner +
> similar), cargo check Full + Lite, svelte-check, chạy thử UI bằng Playwright.

> **Sửa CI macOS: runner đã bị GitHub ngừng.** `macos-13` ngừng 4/12/2025, `macos-14` ngừng 2/11/2026
> → workflow cũ không chạy được job Mac nào. Đổi sang `macos-15` (Apple Silicon) + `macos-15-intel`
> (Intel — image x86_64 cuối cùng của GitHub, hỗ trợ tới ~8/2027; sau đó cần cross-compile bản Intel
> từ máy arm). Node build 20 → 22 (Node 20 đã hết hỗ trợ). Verify: YAML hợp lệ; chưa chạy workflow thật.

> **Công cụ văn phòng — Nhóm 1 (`tools.rs`, mục "Công cụ").** Chạy offline, thuần Rust, có cả ở bản
> Lite: (1) **Nén .zip** file/thư mục (file vốn đã nén như jpg/mp4/docx để Stored, còn lại Deflate;
> tuỳ chọn chuyển bản gốc vào Thùng rác — CHỈ sau khi đọc lại file zip, khớp số file, tổng byte và
> CRC) + **giải nén .zip / .tar.gz / .tgz / .7z** vào thư mục mới (chặn zip-slip, `..`, đường dẫn
> tuyệt đối, symlink; trần 50 GB / 200k file; zip/7z có mật khẩu báo rõ). (2) **Ảnh → PDF** A4, tự
> chọn trang dọc/ngang, JPEG nhúng nguyên byte (không giảm chất lượng), ảnh xoay EXIF được dựng
> đứng. (3) **PDF**: gộp (chép MediaBox/Resources kế thừa trước khi đổi cha), lấy trang ("1-3, 5",
> "8-"), tách từng trang (≤500), xoay 90/180/270. (4) **Giảm dung lượng ảnh**: thu về 1920/1280 px,
> JPG chất lượng Cao/Vừa, tuỳ chọn đổi PNG/WebP/BMP→JPG; chỉ giữ khi nhỏ hơn; giữ ngày sửa; tuỳ chọn
> thay bản gốc (gốc vào Thùng rác). Quy tắc chung: KHÔNG ghi đè/sửa file gốc, kết quả là file mới cạnh
> gốc với tên không trùng, ghi ra file tạm `.<tên>.part` rồi mới đổi tên. Ghi lịch sử (loại "Công
> cụ"). Dependency: `lopdf` (không bật chrono/rayon), `flate2`, `tar` (đã có trong cây phụ thuộc),
> `sevenz-rust2` (chỉ giải nén). Verify: cargo test 6/6 (zip roundtrip, zip-slip, tar.gz + 7z, ảnh→PDF
> + gộp + lấy trang + tách + xoay, phân tích dải trang, giảm ảnh), poppler `pdfinfo`/`pdftoppm` đọc
> và vẽ đúng PDF tạo ra, cargo check Full + Lite, svelte-check, chạy thử UI bằng Playwright.

> **Công cụ văn phòng — Nhóm 2 (`office.rs`).** (1) **Văn bản → PDF** (.doc/.docx/.odt/.rtf/.txt,
> .xls/.xlsx/.ods/.csv, .ppt/.pptx/.odp): dùng **LibreOffice** nếu có (tìm ở /Applications,
> %ProgramFiles%, PATH + /opt/homebrew/bin), chạy headless với **hồ sơ riêng** trong app data (không
> đụng/không bị chặn bởi LibreOffice người dùng đang mở); trên Windows nếu không có LibreOffice thì
> dùng **Microsoft Office qua COM** (PowerShell, đường dẫn truyền qua biến môi trường, không chèn vào
> script) — nhánh này CHƯA test được (sandbox Linux). Kiểm tra chữ ký file trước khi chuyển (docx/xlsx/
> pptx/odt phải là ZIP, doc/xls/ppt là OLE…) vì LibreOffice "chuyển thành công" cả file hỏng thành PDF
> rác. (2) **Giảm dung lượng PDF**: **Ghostscript** nếu có (3 mức /screen, /ebook, /printer), không
> có thì nén cơ bản không mất chất lượng (lopdf). Chỉ giữ bản nhỏ hơn. Mọi tiến trình ngoài có giới
> hạn 180 s/file (quá hạn thì kill), không hiện cửa sổ console trên Windows. UI: 2 thẻ mới, tự kiểm tra
> phần mềm, chưa có thì nút mở trang tải + "Kiểm tra lại". Verify: cargo test 6/6 với LibreOffice 24.2
> + Ghostscript 10.02 thật (docx + csv → PDF, file hỏng bị bỏ qua, nén 3 mức nhỏ dần, PDF hỏng bị bỏ
> qua, timeout kill), pdftotext xác nhận chữ tiếng Việt có dấu giữ nguyên, cargo check Full + Lite,
> svelte-check, Playwright.

> **BIZZTALK — đổi tên + giao diện mới (theo thiết kế "BIZZTALK · Trang chủ (gọn)", B2 núi đêm).**
> Đổi tên hiển thị: productName/tiêu đề cửa sổ "BIZZTALK" (Lite: "BIZZTALK Lite"), tên bộ cài trong CI
> `BIZZTALK-…`, hướng dẫn cài đặt. GIỮ NGUYÊN identifier (com.personaldatalayer.desktop / .lite) nên
> thư mục dữ liệu, index, cài đặt của người dùng cũ còn nguyên; app cũ đã cài vẫn tồn tại dưới tên cũ.
> Giao diện: theme tối toàn app (đổi token trong app.css; thêm `--surface` vốn bị dùng mà chưa khai báo),
> font đóng gói offline (Be Vietnam Pro + Chakra Petch, ~530 KB), thanh bên mới có logo + nhãn
> (Trang chủ, Công cụ, Dọn dẹp, Sắp xếp, Hỏi tài liệu [chỉ Full], Cài đặt). **Trang chủ mới** (HomeView):
> lời chào theo tên trong hồ sơ, nền núi đêm, ô hỏi hiểu lệnh bằng quy tắc (`lib/intent.ts`, chạy cả bản
> Lite; câu không hiểu → chuyển sang Hỏi tài liệu ở bản Full, gợi ý câu mẫu ở bản Lite), 6 ô công cụ dẫn
> thẳng tới công cụ tương ứng, thanh ổ đĩa 20 ô dùng số liệu THẬT (lệnh `disk_usage`: statvfs /
> GetDiskFreeSpaceExW), "Dọn nhanh" mở Dọn dẹp và tự quét thư mục Tải về. Thanh trên cùng cũ chỉ còn
> trong Hỏi tài liệu. Sửa các màu sáng viết cứng (banner quyền, ô biểu tượng) cho hợp nền tối.
> Verify: intent 14/14 câu mẫu, svelte-check 0 lỗi/0 cảnh báo, vite build, cargo check (Lite), soát
> ảnh chụp mọi màn hình bằng Playwright (không lỗi JS).

> **macOS: sửa lỗi "BIZZTALK is damaged and can't be opened".** Bản build CI chưa ký Apple Developer ID;
> chữ ký ad-hoc do linker tạo bị mất hiệu lực sau khi Tauri ghép bundle (thêm Info.plist/resources) →
> Gatekeeper báo "damaged" cho file tải bằng trình duyệt. Thêm `bundle.macOS.signingIdentity = "-"` để
> Tauri ký ad-hoc LẠI toàn bộ .app ở bước cuối → macOS chuyển sang cảnh báo "Apple could not verify" có nút
> "Open Anyway" (System Settings → Privacy & Security), không cần Terminal. Hướng dẫn cài đặt cập nhật: kéo
> vào Applications trước khi mở (mở thẳng trong .dmg cũng báo "damaged"), quy trình Open Anyway của macOS
> 15, `xattr -cr` làm dự phòng. Muốn mở không cảnh báo: cần tài khoản Apple Developer (99 USD/năm) để ký
> Developer ID + notarize trong CI. Chưa kiểm trên Mac thật.

> **Đợt 1 lộ trình (LO-TRINH-TINH-NANG.md): giấy tờ — `dossier.rs`, cả Lite và Full.**
> (1) **Đóng dấu bản sao**: chữ chéo 30° lặp dày, mờ (xám/đỏ/xanh), tuỳ chọn thêm ngày; vẽ bằng font
> DejaVu Sans Bold đóng gói kèm (đủ dấu tiếng Việt, giấy phép trong `assets/fonts`); với PDF là lớp ảnh trong
> suốt (SMask) phủ lên mỗi trang, nội dung cũ bọc q/Q. (2) **Hồ sơ nộp online**: ảnh (cả HEIC) + PDF theo thứ
> tự → "làm nét giấy tờ" (cắt nền theo Otsu + lùi 1%, cân bằng từng kênh màu cho giấy trắng, tuỳ chọn đen
> trắng) → một PDF → tuỳ chọn đóng dấu → **dưới X MB** (500 KB/1/2/5 MB). (3) **Nén về dung lượng mục
> tiêu** cho PDF/ảnh: nén lại ảnh bên trong PDF bằng Rust (giảm cạnh + JPEG theo thang 8 mức), Ghostscript
> /screen nếu có và vẫn chưa đạt; không đạt thì giữ bản nhỏ nhất và báo rõ. (4) **HEIC**: macOS qua `sips`,
> Windows qua WIC/HEIF extension (PowerShell, chưa kiểm). Tách lõi dùng chung trong tools.rs
> (`image_pages_doc`, `merge_docs`). UI: 2 thẻ đầu trang Công cụ; ô Trang chủ "Hồ sơ nộp online" thay
> "Công cụ văn phòng"; ô lệnh hiểu "đóng dấu…", "hồ sơ / dịch vụ công / chụp giấy tờ". Verify: **29/29 test
> Rust trong crate thật** (`cargo test --no-default-features --lib`), soát mắt ảnh/PDF đóng dấu + hồ sơ qua
> poppler, `npm run test:intent` 21/21, svelte-check, Playwright.

> **Đợt 2: Dọn Zalo + lọc ảnh mờ/tối/chụp màn hình (cả Lite và Full).** Lần quét "Ảnh gần giống" đo luôn độ
> nét (phương sai Laplacian trên bản 256 px) và độ sáng trung bình — mỗi ảnh chỉ giải mã 1 lần, cache có
> version nên cache cũ tự tính lại. Thẻ mới "Ảnh có thể bị mờ" (< 35, bỏ ảnh < 240 px), "Ảnh quá tối" (sáng
> < 38), "Ảnh chụp màn hình" (theo tên/thư mục, chuẩn hoá NFD của macOS); không chọn sẵn, xem dạng lưới ảnh.
> Ngưỡng mới hiệu chỉnh trên ảnh thử — cần xem trên ảnh thật. **Dọn Zalo**: lệnh `zalo_folders` tìm "Zalo
> Received Files" (Documents/Downloads/Desktop/home, OneDrive) — chỉ file đã nhận, không đụng dữ liệu tin
> nhắn — và mở bằng bộ Dọn dẹp sẵn có (trùng, lớn, cũ, ảnh giống…). Màn Dọn dẹp trống có nút nhanh "Tải về"
> và "Zalo (dung lượng)"; ô lệnh hiểu "dọn zalo". Verify: test similar 4/4 (thêm mờ/tối + cache cũ),
> intent 22/22, cargo check, svelte-check, Playwright.

> **Đợt 3: Chuyển file với điện thoại + Két sắt riêng tư (cả Lite và Full).** `transfer.rs`: server HTTP nhỏ
> (tiny_http) trên IP mạng nội bộ, cổng ngẫu nhiên, đường dẫn chứa mã ngẫu nhiên 128-bit (sai mã → 404),
> QR (SVG) để điện thoại quét; trang tiếng Việt trên điện thoại gửi file lên (PUT, tên được làm sạch, ghi file
> tạm rồi đổi tên, tối đa 4 GB/file) và tải về các file người dùng chọn chia sẻ; tự dừng sau 15 phút không dùng.
> `vault.rs`: Argon2id (64 MiB, 3 vòng) → khoá; mỗi file XChaCha20-Poly1305 dạng STREAM 64 KiB (BE32, cờ khối
> cuối), tên/kích thước mã hoá riêng, nội dung gắn với nonce siêu dữ liệu; trên đĩa chỉ là `<id ngẫu
> nhiên>.bzv` + `vault.json` (salt, tham số, giá trị kiểm tra). Cất xong giải mã lại so từng byte rồi mới cho
> chuyển bản gốc vào Thùng rác. Không có khôi phục mật khẩu (UI bắt xác nhận). Két tự khoá khi rời màn hình.
> Tìm file nhạy cảm theo tên (CCCD, hộ chiếu, sao kê, hợp đồng…, bỏ dấu kể cả tên NFD của macOS) ở Màn hình
> nền/Tài liệu/Tải về. Verify: **37/37 test Rust trong crate thật** (gồm server đầu-cuối: trang, upload, download,
> sai mã 404; két: khối biên 64 KiB, file rỗng, sai mật khẩu, sửa 1 byte bị phát hiện, id chứa "../" bị chặn),
> intent 24/24, svelte-check, Playwright. Windows có thể hỏi quyền tường lửa khi bắt đầu chia sẻ.

> **Đợt 4: Hoá đơn điện tử (Lite).** `invoice.rs`: đọc XML hoá đơn theo chuẩn Tổng cục Thuế (không phụ thuộc
> namespace; ký hiệu, số, ngày, người bán/mua + MST, tiền trước thuế/thuế/tổng, mã CQT). Công cụ mới "Hoá đơn
> điện tử": chọn file .xml hoặc cả thư mục → **chép** (không di chuyển) sang "Hoa don (da sap xep)"/<năm-tháng>/<người
> bán>/ với tên "ngày - người bán - số HĐ - số tiềnđ.xml", kèm PDF cùng tên nếu có; hoá đơn trùng (cùng MST
> người bán + ký hiệu + số) chỉ lấy 1 lần; xuất "Tong hop hoa don.xlsx" (định dạng #,##0, dòng tiêu đề cố định,
> bộ lọc, dòng TỔNG CỘNG bằng công thức SUM). Ô lệnh hiểu "hoá đơn". Verify: **39/39 test Rust trong crate thật**,
> file Excel mở được bằng openpyxl và LibreOffice (tổng đúng), intent 25/25, svelte-check. Bản Full (đọc hoá đơn
> PDF/ảnh bằng OCR + AI) làm sau.

> **Đợt 5: "Nói là làm".** *Lite*: ô lệnh hiểu tham số — dung lượng ("nén pdf dưới 1,5MB", "hồ sơ online dưới
> 1MB" → chọn sẵn mức, thêm mức lạ như 3 MB), chữ đóng dấu (trong ngoặc kép hoặc sau "chữ:"), thư mục quen
> (Tải về, Màn hình nền, Tài liệu, Thư viện ảnh) và danh sách dọn (trùng, lớn, cũ, rác, rỗng, ảnh giống/mờ/tối,
> chụp màn hình; cả trong Zalo). Quét xong mở thẳng danh sách đó; không có gì thì báo rõ ở đầu trang.
> *Full*: câu luật không hiểu → AI local (Ollama, `format: json`, nhiệt độ 0) chọn 1 trong 20 việc; app kiểm lại
> từng trường (việc lạ, thư mục lạ, dung lượng âm → bỏ), không khớp thì chuyển sang Hỏi tài liệu như cũ.
> **Giọng nói offline**: nút micro trên ô lệnh (chỉ bản Full) — ghi âm trong app, đổi sang 16 kHz PCM, whisper.cpp
> (`whisper-rs`, CPU, mô hình small 5-bit ~190 MB tải 1 lần vào thư mục dữ liệu app bằng curl, kiểm cỡ + mã ggml)
> chuyển thành chữ tiếng Việt rồi chạy như gõ. Tự dừng sau 15 giây. macOS: thêm entitlement micro. Verify: intent
> 47/47 (gồm 8 ca JSON AI xấu/độc), test Rust parse_command với Ollama giả lập, test voice (PCM, lọc "[âm nhạc]",
> từ chối model hỏng/âm thanh ngắn), whisper.cpp biên dịch được, Playwright micro giả (ghi → chữ → mở đúng công
> cụ). **Chưa kiểm được** nhận giọng thật (mạng máy ảo chặn tải mô hình) và quyền micro trong WebView mac/Windows.

> **Đợt 6a: Tìm file nhanh toàn máy (cả Lite và Full).** `finder.rs`: danh mục TÊN file của cả thư mục người
> dùng (bỏ thư mục ẩn, Library/AppData, node_modules, gói .app/.photoslibrary…, không theo symlink, tối đa 400k mục),
> lập nền ở luồng riêng khi mở ô tìm lần đầu, làm mới sau 10 phút. Tìm trong bộ nhớ: mọi từ phải có trong tên, bỏ dấu
> (cả tên NFD của macOS), xếp theo khớp đúng tên / đầu tên / nguyên từ + mới sửa gần đây + nông hơn. Mở: phím tắt
> toàn máy ⌘⇧Space (Windows Ctrl+Shift+Space, bật/tắt trong Cài đặt — báo lỗi nếu app khác chiếm), ⌘K/Ctrl+K trong
> app, nút "Tìm file" ở Trang chủ, hoặc gõ "tìm file hợp đồng thuê nhà" / "file báo cáo quý 3 ở đâu". Enter mở file,
> ⌘/Ctrl+Enter hiện trong thư mục. Verify: test Rust finder (bỏ đúng thư mục cấm, khớp tên NFD, xếp hạng, giới hạn),
> **41/41 test Rust**, intent 50/50, svelte-check, Playwright (⌘K, gõ, ↑↓, Esc, lệnh "tìm file…").
> Cập nhật tự động và ký số bộ cài: cần quyết định/chứng thư của chủ app — chưa làm.

> **AI LOCAL – bước 1: hỏi đáp mạch lạc hơn (Full).** Nguyên nhân cũ: ảnh không nằm trong danh sách nguồn (chỉ lấy
> "document"), câu "tóm tắt" không được nhận diện và nhánh tổng quan cần ≥ 2 tài liệu, AI chỉ thấy ~8 mẩu rời,
> không có lịch sử hội thoại, bước viết lại câu hỏi ngẫu nhiên, prompt cấm suy luận. Nay (`stores/docread.ts`,
> `chat.ts`, `llm.rs`): nguồn gồm cả ảnh; tài liệu nhỏ đọc nguyên văn (có mốc [Trang n]); "tóm tắt / nói về gì /
> là gì" → bản tóm tắt có cấu trúc (một câu, ý chính, việc cần làm), tài liệu dài tóm từng phần (tối đa 8, lấy mẫu
> đều) rồi gộp; nguồn không đọc được → giải thích (chưa có OCR / ảnh không có chữ / scan); 4 lượt hội thoại gần
> nhất gửi kèm; câu nối tiếp ("còn điều 5?") tìm cùng câu trước; nhiệt độ 0–0.1, seed 7; `num_ctx` tự giãn
> 4k→8k theo độ dài; prompt mới cho tổng hợp/suy luận từ tài liệu nhưng cấm thông tin ngoài. Verify: `npm run
> test:docread` 23/23, test Rust prompt + tham số với Ollama giả lập, svelte-check. Chưa đo với mô hình thật
> (máy ảo không tải được Ollama).

> **AI LOCAL – bước 2: hồ sơ tài liệu + OCR có sẵn (Full).** Khi thêm file, chạy nền `llm::profile_doc` (JSON,
> nhiệt độ 0.1, seed 7) tạo hồ sơ: loại giấy tờ (15 loại: hợp đồng, hoá đơn, bài báo khoa học, luận văn…), tiêu
> đề, tóm tắt, ngày, các bên, số tiền, số hiệu, thời hạn, từ khoá. Mọi số/tên mô hình đưa ra đều được đối chiếu
> lại với văn bản — cái nào không có trong tài liệu bị bỏ. Hồ sơ lưu cạnh bản tóm tắt (`doc_summaries.profile`),
> tóm tắt được nhúng vector để tìm theo nghĩa; Xem trước hiện thẻ hồ sơ; khi hỏi đáp, hồ sơ của từng file đi
> trước các đoạn trích làm "bản đồ" tài liệu. OCR: `enrich::AutoOcr` dùng Apple Vision (osascript JXA, tiếng Việt
> từ macOS 14) hoặc Windows.Media.Ocr (PowerShell 5.1), đọc được cả PDF scan mà không cần poppler; Tesseract
> chỉ dùng khi OCR của hệ điều hành không có tiếng Việt hoặc lỗi. Verify: **47/47 test Rust** (hồ sơ bỏ dữ kiện
> bịa, phân tích kết quả OCR), docread 25/25, intent 50/50, svelte-check. Kịch bản Vision/Windows OCR chưa chạy
> được trong máy ảo Linux — cần thử trên Mac/Windows thật. Windows chỉ đọc tốt tiếng Việt khi máy có gói OCR
> tiếng Việt (Cài đặt → Ngôn ngữ → Tiếng Việt).

> **AI LOCAL – bước 3: không gian làm việc + việc nhanh văn phòng.** Mỗi phiên chọn "dùng cho": Chung, Môn học,
> Luận văn/nghiên cứu, Dự án, Văn phòng — đổi thứ tự nút và thêm một dòng bối cảnh cho AI (sinh viên: giải thích
> dễ hiểu; nghiên cứu: chặt chẽ, ghi nguồn; văn phòng: chú ý số hiệu, ngày, tiền, hạn). Nút **⚡ Việc nhanh**
> (`QuickActions.svelte`, `stores/work.ts`, `stores/worktasks.ts`, `workdocs.rs`): tóm tắt; **trích bảng ra Excel**
> ("8.000.000 đồng", "1.234,5" thành số thật, SĐT/CCCD/MST giữ dạng chữ, số không có trong tài liệu bị để trống);
> **so sánh 2 bản** từng điều/khoản bằng thuật toán LCS (bỏ qua khác biệt xuống dòng; chạy cả bản Lite, không cần
> AI), AI giải thích ảnh hưởng, xuất báo cáo Word; **biên bản họp** và **soạn văn bản** theo 8 mẫu Việt Nam — thiếu
> thông tin thì để […], không bịa; sửa trực tiếp trước khi lưu. File Word theo NĐ 30/2020 (A4, lề 20/20/30/15 mm,
> Times New Roman 13, Quốc hiệu – Tiêu ngữ căn giữa, tiêu ngữ gạch chân, bảng có khung), lưu vào
> Tài liệu/BIZZTALK, không ghi đè. Verify: **51/51 test Rust** (số kiểu VN, so sánh điều khoản, docx/xlsx, prompt
> + chống bịa với Ollama giả lập), `npm run test:work` 11/11, docread 25/25, intent 50/50, svelte-check,
> Playwright (chọn loại không gian, việc nhanh, so sánh → lưu Word, soạn đơn → sửa → lưu, trích bảng → lưu
> Excel), mở file Word/Excel bằng LibreOffice. Chưa đo với mô hình Ollama thật.

> **AI LOCAL – bước 4: gói sinh viên.** Nút ⚡ Việc nhanh có thêm **Ghi âm** (`mic.ts` gửi PCM 16 kHz mỗi 4 giây
> → `audio.rs` ghi WAV, header luôn hợp lệ nên lỡ tắt máy vẫn nghe được; có cả bản Lite), **Chép lời** (Full:
> `voice.rs::transcribe_file` đọc .m4a/.mp3/.wav/.flac/.ogg bằng symphonia, chia đoạn 2 phút, bỏ im lặng, lọc câu
> ảo giác kiểu "Hãy subscribe…", đoạn văn ~45 giây có mốc [mm:ss], hiện % + thời gian còn lại, dừng được; bản ghi
> lưu cạnh file ghi âm và tự thêm vào phiên; có thể chép lời xong làm luôn đề cương hoặc biên bản), **Đề cương ôn
> tập** (→ Word), **Thẻ ghi nhớ** (ôn kiểu Leitner 1–3–7–16 ngày trong `StudyPanel.svelte`, phím cách/1/2; lưu
> Excel hoặc sao chép dán vào Quizlet) và **Trắc nghiệm** (A–D, giải thích + trang nguồn, chấm thang 10 kiểu
> "7,5 điểm", đề Word đáp án ở cuối). Chống bịa: thẻ/câu hỏi phải trùng ≥ 50–60% từ với tài liệu, 4 lựa chọn
> khác nhau. Verify: **54/54 test Rust** (ghi→đọc WAV, đổi tần số mẫu, đoạn văn có mốc giờ, thẻ/câu hỏi bám
> nguồn), `npm run test:study` 11/11, work 11/11, docread 25/25, intent 50/50, svelte-check, giải mã m4a/mp3
> thật, Playwright với micro giả (ghi → dừng → chép lời + đề cương, ôn thẻ, làm bài). Chưa thử Whisper/Ollama
> thật và quyền micro trên Mac/Windows thật.

> **AI LOCAL – bước 5: gói nghiên cứu.** Không gian “Luận văn / nghiên cứu” đưa lên đầu 3 việc mới. **Thư viện &
> trích dẫn** (`research.rs`, `cite.ts`, `stores/library.ts`, `LibraryPanel.svelte`): đọc offline từ trang đầu tài
> liệu (cả bản Lite) — DOI, năm (ưu tiên “(2021)” ở đầu tạp chí → ngày đăng → ngày nhận), tên bài (nối dòng tên
> viết HOA bị xuống dòng, đổi về chữ thường nhưng giữ tên riêng: “tỉnh Nghệ An”, “Việt Nam”, “COVID-19”), tác giả
> (bỏ học hàm học vị và số chú thích), “Tạp chí … Tập 17, Số 3, tr. 45-58”, thông tin Title/Author trong PDF (bỏ
> tên rác “Microsoft Word - …”); bản Full nhờ AI điền chỗ trống, mỗi trường phải có trong văn bản. Ba kiểu trích
> dẫn: chuẩn luận văn Việt Nam (nhóm tài liệu tiếng Việt / nước ngoài, tác giả Việt viết đủ họ tên và xếp theo
> tên, tác giả nước ngoài “Họ, Tên viết tắt”), APA 7 (“Nguyễn, V. A.”, trong bài “(Nguyễn & Trần, 2022)”, “và cộng
> sự”), IEEE. Sửa thông tin bằng biểu mẫu chữ to; lưu Word đúng in nghiêng, thụt dòng treo. **Tóm tắt bài nghiên
> cứu** (`llm::paper_summary`, Full): 7 mục có số trang, ý không khớp hoặc con số không có trong bài bị bỏ. **Bảng
> tổng quan tài liệu** → Excel (Lite: tác giả, năm, tên, nơi công bố). Hỏi đáp trong không gian nghiên cứu: mỗi
> nguồn kèm cách trích dẫn để AI ghi (Tác giả, năm, tr. n). Verify: **59/59 test Rust** (đọc thông tin bài tiếng
> Việt/Anh, tên riêng, năm, PDF thật tạo bằng LibreOffice, AI bịa tác giả/số bị loại, Word in nghiêng), `npm run
> test:cite` 32/32, work 12/12, các bộ test khác, svelte-check, Playwright (thư viện → đổi kiểu → sửa → lưu Word,
> bảng tổng quan, tóm tắt bài). Chưa đo với Ollama thật; không tra DOI trên mạng (giữ chạy offline).

> **AI LOCAL – bước 6: tìm kiếm tốt hơn, đọc ảnh, chế độ nâng cao.** **Tìm không dấu** (`store.rs`, `rerank.rs`): chỉ
> mục từ khoá lưu chữ đã bỏ dấu (“hop dong dat coc” tìm ra “hợp đồng đặt cọc”, “đ” → “d”); chỉ mục cũ tự làm lại một
> lần khi mở. Số tiền “8.000.000” tìm như một cụm. Kết quả từ khoá + vector được **xếp hạng lại** theo trùng từ,
> trùng cặp âm tiết, trùng cụm, đúng con số và đúng dấu (“bàn” khác “bạn”). Bản Lite giờ tìm được bằng từ khoá dù
> không có mô hình vector. Vẫn dùng vector E5-small (384 chiều): đổi sang bge-m3 cần tính lại toàn bộ chỉ mục, để
> sau khi có bộ câu hỏi đo. **Đọc ảnh** (`llm::vision_read`, lệnh `vision_read`): ảnh, HEIC, PDF scan (tối đa 10
> trang) được mô hình đọc ảnh trên máy (gemma3:4b / qwen2.5vl:7b) chép lại nguyên văn, chữ không rõ ghi “[không rõ]”;
> dùng tự động khi OCR không ra chữ. **Chọn mô hình theo RAM** (`models.ts`, Cài đặt → AI): dưới 8 GB qwen3:1.7b,
> 8 GB qwen3:4b + gemma3:4b, từ 16 GB qwen3:8b + qwen2.5vl:7b, có nút tải. **Chế độ nâng cao** (`cloud.rs`,
> `stores/cloud.ts`, `ConsentDialog.svelte`, `AiExtras.svelte`): không bắt buộc, dùng API key của chính người dùng
> (OpenAI, Gemini, Anthropic hoặc máy chủ trên máy như LM Studio); khoá lưu trong file chỉ chủ máy đọc được (0600),
> giao diện không bao giờ thấy lại khoá; chỉ nhận https (http chỉ cho localhost). Bật theo từng lần mở app, và
> **mỗi câu hỏi đều hiện hộp đồng ý** nói rõ gửi tới đâu, câu hỏi, file nào, bao nhiêu ký tự; chọn “Không gửi” thì
> chỉ hiện đoạn trích trên máy. Câu trả lời ghi rõ “đã gửi lên mạng theo đồng ý của bạn”. Verify: **66 test Rust**,
> `npm run test:models` 7/7, các bộ test khác, svelte-check, Playwright (cài đặt mô hình, lưu khoá, từ chối rồi đồng
> ý gửi). Chưa thử với Ollama đọc ảnh thật và nhà cung cấp thật.

> **AI LOCAL – bộ đo chất lượng** (`eval/`, `src-tauri/src/eval.rs`): 12 tài liệu mẫu tự soạn và 93 câu hỏi tiếng
> Việt chia 7 loại (đúng từ, không dấu, diễn đạt khác, con số, viết tắt, hỏi tiếng Việt về tài liệu tiếng Anh, câu
> không có trong tài liệu). `npm run eval` đo tìm kiếm từ khoá và ghi `eval/ket-qua/tim-kiem-tu-khoa.md`: đúng đoạn
> ở hạng 1 89%, top 5 97%, MRR 0,91; yếu nhất là hỏi tiếng Việt về tài liệu tiếng Anh (25% — cần vector) và câu
> “bao nhiêu phần trăm”. Test chặn nếu top 5 tụt dưới 92%. Bản Full: `eval_search_vector` (từ khoá + vector) và
> `eval_answers` (AI trả lời đúng ý, biết từ chối, không bịa số) chạy trên máy có mô hình; chưa chạy ở đây.

> **Két sắt đọc nội dung + hoá đơn PDF/ảnh + từ đồng nghĩa.** **Tìm giấy tờ nhạy cảm theo nội dung**
> (`sensitive.rs`, nút “Đọc cả nội dung file” trong Két sắt): mở PDF, Word, Excel, văn bản và (tuỳ chọn) đọc chữ ảnh
> bằng OCR của máy để nhận ra căn cước/CMND, hộ chiếu (cả dòng mã P<VNM), thẻ ngân hàng (số 16 chữ số đúng thuật
> toán Luhn), sao kê, sổ đỏ, khai sinh, bằng lái, phiếu lương, BHXH/BHYT, kết quả khám bệnh, ghi chú mật khẩu. Mỗi
> loại cần hai dấu hiệu (bài báo chỉ nhắc “căn cước” không bị báo nhầm); lý do hiện bằng tiếng Việt, số giấy tờ chỉ
> hiện 3 số cuối; tối đa 3 phút mỗi lần quét. **Hoá đơn PDF/ảnh** (`invoice_text.rs`): đọc nhãn song ngữ “Ký hiệu
> (Serial)”, “Số (No.)”, “Ngày … tháng … năm …”, “Đơn vị bán hàng”, “Mã số thuế” (cả số bị OCR tách rời), “Cộng
> tiền hàng”, “Tiền thuế GTGT”, “Tổng tiền thanh toán”; chỉ có PDF/ảnh (không có XML cùng tên) mới đọc theo cách
> này; cột “Ghi chú” trong Excel nhắc đối chiếu và báo khi tiền hàng + thuế ≠ tổng. Bật AI thì AI điền chỗ thiếu,
> giá trị nào không có trong văn bản bị bỏ. **Từ đồng nghĩa khi tìm** (`rerank.rs`): “đuổi việc” ↔ “sa thải”, “cưới
> vợ” ↔ “kết hôn”, CCCD, BHXH, MST, VAT ↔ GTGT, “quý 3” ↔ “quý III”, “phần trăm” ↔ “%”… Đo lại: đúng đoạn hạng 1
> 89→90%, top 3 93→94%, top 5 giữ 97%; câu “bao nhiêu phần trăm” vẫn chưa lên đầu. Verify: 75 test Rust đạt (PDF hoá đơn
> thật tạo bằng LibreOffice, AI giả lập), svelte-check, Playwright (Két sắt đọc nội dung).

> **Dọn Zalo trên Mac.** Đã xác nhận trên máy thật: Zalo bản Mac lưu file nhận được ở `~/Library/Application
> Support/ZaloData/media/<mã tài khoản>/ZaloDownloads` — mỗi tài khoản đăng nhập một thư mục (có máy lên tới hàng
> chục GB). App tìm các thư mục này (cùng “Zalo Received Files” của Windows), hiện “Zalo – tài khoản …6290” kèm
> dung lượng, xếp thư mục lớn nhất lên đầu. Chỉ đụng tới thư mục ZaloDownloads, không bao giờ đụng dữ liệu tin
> nhắn (`ZaloData/Partitions`…); xoá đi vào Thùng rác và có lưu ý file cũ có thể không mở lại được trong khung chat.

> **Giấy tờ & hạn (cả Lite và Full, không cần AI).** Công cụ mới lưu ngày hết hạn của CCCD, hộ chiếu, giấy phép lái
> xe, bảo hiểm xe, đăng kiểm, thẻ BHYT, visa, hợp đồng. “Thêm từ file”: app đọc chữ PDF/ảnh ngay trên máy
> (`papers.ts`: nhận dạng loại giấy tờ, “có giá trị đến”, “từ … đến …”, “không thời hạn”; không chắc thì nhắc người
> dùng xem lại), ngày luôn hiện và nhập kiểu dd/mm/yyyy. Nhắc theo loại (hộ chiếu trước 6 tháng / 2 tháng / 2 tuần,
> bảo hiểm xe trước 30 / 7 / 1 ngày…) bằng thông báo của hệ điều hành (`tauri-plugin-notification`, vẫn chạy khi app
> nằm ở khay) và băng nhắc trên Trang chủ; mỗi mốc chỉ nhắc một lần, đổi ngày thì nhắc lại từ đầu. Kèm cách gia hạn
> bằng lời dễ hiểu (VNeID, Cổng dịch vụ công, VssID…). Chỉ lưu loại, tên gọi, ngày và đường dẫn file trong
> `papers.json` trên máy — không lưu số CCCD hay họ tên. Mở từ câu lệnh (“nhắc hạn bảo hiểm xe”), từ “Mở bằng
> BIZZTALK”, và tìm file có tên giống giấy tờ trên máy. Verify: `npm run test:papers`, 87 test Rust, kiểm tra Full +
> Windows, Playwright (đọc ngày từ file bảo hiểm, nhập sai ngày, thông báo, băng nhắc).

> **Tự cập nhật trong app (không cần tài khoản Apple/Microsoft).** `update.rs` dùng `tauri-plugin-updater` với
> khoá ký riêng của dự án (minisign): khoá công khai build sẵn vào app (`BIZZTALK_UPDATER_PUBKEY`), gói sai chữ ký
> bị từ chối. Mỗi bản phát hành có `latest-full.json` / `latest-lite.json` nên Gọn nhẹ chỉ lên Gọn nhẹ. App tự hỏi
> GitHub tối đa mỗi ngày một lần (tắt được), hiện băng “Đã có BIZZTALK x.y.z — Cập nhật ngay” ở Trang chủ, tải có
> thanh tiến độ, rồi khởi động lại; lỗi được nói bằng lời dễ hiểu (Mac chạy từ .dmg → nhắc kéo vào Applications;
> sai chữ ký → không cài). Giao diện không có quyền gọi trình cập nhật, chỉ lõi Rust. Workflow phát hành ghi số
> phiên bản từ tag vào cả 3 file, ký gói, tạo file `latest-*.json` (`tools/phat-hanh/`). Bản build chưa có khoá vẫn
> dùng nút “Tải bản mới” như cũ. Cách tạo khoá và đặt Secrets: [CAP-NHAT.md](CAP-NHAT.md). Verify: 91 test Rust,
> `test:update`, `test:phathanh`, kiểm tra Full + Windows, Playwright (tải thành công → khởi động lại; sai chữ ký → báo lỗi).

> **Nhắc giấy tờ trên điện thoại + Kiểm tra bảo mật có giấy tờ.** Trong “Giấy tờ & hạn”: “Quét mã bằng điện thoại”
> tạo file lịch `.ics` (mỗi giấy tờ một sự kiện cả ngày, nhắc 9:00 sáng theo các mốc của từng loại và đúng ngày hết
> hạn) rồi chia sẻ qua Wi-Fi nhà bằng máy chủ chuyển file sẵn có. Máy chủ trả `.ics` dạng `text/calendar` để iPhone
> hiện “Thêm tất cả”. Hoặc “Lưu file lịch (.ics)…” để gửi cho chính mình / nhập vào Google Lịch. File lịch chỉ có tên
> gọi, ngày và cách gia hạn; phần lõi chỉ ghi file bắt đầu bằng `BEGIN:VCALENDAR`, đuôi `.ics`. Kiểm tra bảo mật
> báo giấy tờ đã/sắp hết hạn, có nút mở thẳng danh sách. Verify: `test:papers` (escape, gấp dòng 75 byte, CRLF, hết
> năm), đọc lại bằng thư viện `icalendar`, 92 test Rust (header `text/calendar` khi tải), Windows, Playwright.
