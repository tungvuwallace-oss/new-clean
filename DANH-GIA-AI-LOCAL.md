# Đánh giá: phát triển "trao đổi với AI" chạy LOCAL, hay tách ra để hoàn thiện Dọn dẹp & Sắp xếp

_Ngày 2026-12-02. Phạm vi: app Asoka (Personal Data Layer), máy tham chiếu MacBook M1 8GB + Windows phổ thông._

> **Cách hiểu yêu cầu:** "trao đổi máy học" ở đây được hiểu là phần **hỏi-đáp/trò chuyện với AI
> về dữ liệu trên máy** (RAG local: embedding E5 + LLM qua Ollama). Nếu ý anh/chị là thứ khác
> (ví dụ chia sẻ model giữa nhiều máy), cần điều chỉnh lại mục 4–5.

## 1. Kết luận ngắn

**Khuyến nghị: tách phần trò chuyện bằng LLM thành module tuỳ chọn, chưa bỏ hẳn.** Lõi sản phẩm là
**Dọn dẹp + Sắp xếp**, chạy được 100% không cần AI. Giữ lại phần AI _nhẹ_ (embedding E5-small,
khoảng 120 MB) cho "Sắp xếp theo chủ đề", vì nó rẻ và tạo khác biệt.

Lý do chính:

1. **Tài nguyên:** trên máy 8GB, khi bật LLM 4B, AI chiếm khoảng 3,5–4 GB RAM. Máy dễ phải dùng
   swap, trong khi dọn dẹp thì gần như không tốn RAM.
2. **Chất lượng có trần:** README đã ghi nhận model 3–4B không liệt kê đúng 100% khi phải tổng hợp
   nhiều tài liệu. Đây là giới hạn của RAG local, sửa prompt không vượt qua được.
3. **Chi phí bảo trì:** phần AI chiếm phần lớn mã nguồn và gần như toàn bộ rủi ro triển khai
   (Ollama runtime, tải model, Windows chưa test thật). Phần Dọn dẹp và Sắp xếp nhỏ, tự chứa và
   test được.

## 2. Hiện trạng (đo từ code)

| Khối | Thành phần | Quy mô |
|---|---|---|
| **AI – LLM/Ollama (trò chuyện)** | `llm.rs`, runtime Ollama (tự tải, `serve`, tắt) trong `lib.rs`, `chat.ts`, `session.ts`, `summaries.ts`, `Home`, `Workspace`, `OllamaSetup` | ~370 dòng Rust (llm) + ~620 dòng runtime/lệnh AI trong lib.rs + ~2.200 dòng frontend |
| **AI – Index/embedding** | `embed.rs`, `chunk.rs`, `facts.rs`, `extract.rs`, `enrich.rs` (OCR), `store.rs` (FTS + sqlite-vec) | ~2.300 dòng Rust; phụ thuộc `fastembed`/ONNX Runtime, `sqlite-vec`, `pdf-extract` |
| **Dọn dẹp + Sắp xếp** | `cleaner.rs` (mới), `CleanerView`, `TopicsView`, `propose_folder_sort` | ~1.300 dòng, **không cần AI** (trừ chế độ "Theo chủ đề") |

## 3. Tính toán tài nguyên (máy M1 8GB)

| Hạng mục | RAM ước tính | Ghi chú |
|---|---|---|
| macOS + trình duyệt + app thường dùng | 4–5 GB | nền thực tế của người dùng |
| App Tauri + webview | 0,3–0,5 GB | |
| Embedding E5-small (ONNX) khi đang index | 0,3–0,5 GB | chỉ lúc index; model ~120 MB |
| **LLM qwen3:4b (Q4)** | **~2,5 GB trọng số + 0,3–0,6 GB KV cache** | thường trú khi Ollama giữ model |
| **Tổng khi bật đủ AI** | **~7,5–9 GB** | vượt 8GB, nên phải dùng swap |
| **Tổng khi chỉ Dọn dẹp/Sắp xếp** | **~4,5–5,5 GB** | thoải mái |

**Thời gian trả lời (ước lượng, cần đo thật bằng bảng ở mục 6):**

- Câu hỏi chi tiết (8 đoạn × ~400 token ≈ 3.500 token ngữ cảnh) trên M1/Metal: xử lý prompt 10–25 s,
  sinh ~300 token ở 15–25 token/s thêm 12–20 s. Tổng **khoảng 20–45 s/câu**.
- Câu hỏi tổng quan theo kiểu "tóm từng tài liệu rồi tổng hợp", với 20 tài liệu: lần đầu khoảng
  **3–5 phút** (các lần sau nhanh nhờ cache).
- Windows không có GPU (chạy CPU): sinh 5–10 token/s, **khoảng 1–2 phút/câu**. Người dùng phổ
  thông khó chấp nhận mức này.
- Ổ đĩa: model khoảng 2,5 GB, Ollama runtime vài trăm MB, E5 120 MB, cộng thêm index.

**So sánh:** quét và dọn 50.000 file chỉ đọc metadata, mất vài giây. Tìm trùng lặp chỉ đọc nội dung
các file _cùng kích thước_, nên thường cũng chỉ mất vài giây đến vài chục giây.

## 4. Ba phương án

| | A. Giữ AI làm lõi | **B. Tách module (khuyến nghị)** | C. Bỏ hẳn AI |
|---|---|---|---|
| Trải nghiệm máy 8GB | Nặng, chậm, dễ swap | Nhẹ; ai muốn thì bật AI | Nhẹ nhất |
| Khác biệt sản phẩm | Cao (nếu chất lượng đủ) | Vừa: sắp xếp theo chủ đề vẫn có embedding | Thấp (nhiều app dọn dẹp miễn phí) |
| Rủi ro triển khai | Cao (Ollama, Windows, tải model) | Thấp với bản Lite; AI cô lập | Thấp |
| Kích thước bộ cài | Lớn (ONNX + model) | Có thể ra 2 bản: Lite và Full | Nhỏ |
| Giữ công sức đã làm | Có | Có | Mất |

## 5. Lộ trình phương án B

| Bước | Nội dung | Ước lượng |
|---|---|---|
| **B0 (đã làm trong commit này)** | Tối ưu Dọn dẹp + Sắp xếp. Sắp xếp **không cần AI** (theo loại file / theo tháng) và tự chuyển sang chế độ này khi thư mục chưa được index (xem mục 7) | xong |
| **B1 (đã làm)** | Cờ `appMode` (Lite / Full), chọn ở bước chào mừng của onboarding hoặc trong Cài đặt. Lite: ẩn Phiên/Chat, bỏ qua hồ sơ và các bước AI, không chạy worker index/reconcile, không khởi động hay dò Ollama, chỉ sắp xếp theo loại/tháng, Cài đặt chỉ còn Chế độ và Ngôn ngữ | xong |
| B2 | Chế độ "Theo chủ đề (AI)" chỉ dùng embedding; đặt tên bằng Ollama nếu có, không có thì dùng nhãn trích xuất (đã có) | 0,5 ngày |
| **B3 (đã làm)** | Cargo feature `ai` (mặc định bật) bọc `fastembed` + ONNX Runtime; bản Lite build `--no-default-features` với `tauri.lite.conf.json` (không gói model 120MB, tên/identifier riêng nên cài song song được), app tự khoá chế độ Lite. Script `build-dmg.sh --lite`, `build-windows.ps1 -Lite`, `npm run tauri:build:lite`; CI build cả 2 bản. Chưa gate `sqlite-vec`/`pdf-extract`/Ollama runtime: chúng nhỏ, gate thêm chỉ làm code rối mà không giảm đáng kể dung lượng Đo thật (build release Linux): gói Lite `.deb` **5,2 MB**, binary 11,8 MB, không có ONNX Runtime và model. Bản Full phải gói thêm model ~120 MB và thư viện ONNX Runtime | xong |
| **B4 (đã làm)** | Không cần AI, chạy cả bản Lite: (1) **Ảnh gần giống**: perceptual hash (dHash 64-bit), đa luồng, cache theo (đường dẫn, cỡ, ngày sửa); đo ~66 ms/ảnh 12MP/luồng, khoảng 1.000 ảnh trong 15–20 s, quét lại tức thì; không chọn sẵn ảnh nào, không chấp nhận xoá hết cả nhóm; chưa hỗ trợ HEIC/RAW. (2) **Tự động sắp xếp** (vd Downloads) theo loại/tháng, chạy khi mở app và mỗi 15 phút, bỏ qua file đang tải dở và file mới sửa < 10 phút, có Hoàn tác (hoàn tác thì tạm tắt quy tắc). (3) **Lịch sử thao tác** (xoá, sắp xếp, hoàn tác, tự động) | xong |
| B5 | Chỉ đầu tư tiếp vào chat AI nếu kết quả đo ở mục 6 đạt ngưỡng | tuỳ kết quả |

## 6. Ngưỡng go/no-go cho chat AI local (đo trên máy thật)

Chạy 20 câu hỏi mẫu (`test-cases-demo.md`) trên M1 8GB và một máy Windows phổ thông:

| Chỉ số | Ngưỡng tiếp tục | Nếu không đạt |
|---|---|---|
| Thời gian ra chữ đầu tiên (streaming) | ≤ 8 s | giảm ngữ cảnh / model nhỏ hơn / chuyển server |
| Trả lời xong câu chi tiết | ≤ 30 s | như trên |
| Đúng và có nguồn (người chấm) | ≥ 80% | giữ chat ở mức "tìm & trích dẫn", bỏ phần sinh câu trả lời |
| RAM tăng thêm khi bật AI | ≤ 3,5 GB, máy không swap | chỉ bật cho máy ≥ 16GB |
| Tỷ lệ cài Ollama/model thành công (tester) | ≥ 90% | đóng gói sẵn runtime, hoặc bỏ |

## 7. Những gì đã tối ưu trong Dọn dẹp & Sắp xếp (commit này)

**Dọn dẹp**

- **Trùng lặp xác nhận từng byte.** Code cũ chỉ băm 64KB đầu và 64KB cuối, nên hai file cùng cỡ,
  khác phần giữa (video, ảnh đĩa, log…) bị báo nhầm là trùng. Xoá theo kết quả đó có thể mất dữ
  liệu. Code mới so theo thứ tự: cùng kích thước, rồi dấu vân tay nhanh, rồi so toàn bộ nội dung.
- **Không bỏ sót.** Code cũ chỉ kiểm tra 400 file ứng viên đầu tiên, mỗi file một lượt gọi IPC.
  Code mới chạy toàn bộ trong Rust, đa luồng.
- **Hard link** (cùng một file vật lý) không bị tính là trùng, vì xoá đi cũng không giải phóng được
  dung lượng.
- **Gợi ý bản giữ lại thông minh hơn:** ưu tiên tên gốc (không phải "copy" hay "(1)"), bản nằm
  ngoài Downloads/temp, đường dẫn ngắn, file cũ nhất.
- **Chặn xoá hết mọi bản sao** của một nhóm trùng, kể cả khi người dùng tự tick tất cả.
- **An toàn dữ liệu app:** không vào `Library`, `AppData`, thư viện Ảnh (`.photoslibrary`), gói
  `.app` hay các gói tương tự. Trước đây, quét thư mục Ảnh có thể gợi ý xoá file bên trong thư viện
  Photos và làm hỏng thư viện.
- **Không đi theo symlink.** Code cũ có thể lặp vô hạn khi gặp vòng symlink.
- **Mới:** mục "Thư mục rỗng". Có cảnh báo khi thư mục quá lớn bị quét dở (trần 50.000 file) và
  khi bỏ qua thư mục được bảo vệ.
- Tính tổng dung lượng đã chọn bằng Map: O(n) thay vì O(n·m), không còn giật khi có hàng chục nghìn
  file. Trạng thái lỗi dùng cờ riêng, không còn đoán bằng cách dò chữ trong thông báo.

**Sắp xếp**

- **Có chế độ không cần AI:** "Theo loại file" và "Theo tháng", áp dụng cho mọi loại file (cả video,
  zip, bộ cài…) và cho kết quả ngay. Chế độ AI chỉ sắp được file đã index nội dung. Khi thư mục chưa
  được index, app tự chuyển sang "Theo loại file".
- **Sửa lỗi Windows:** `canonicalize` trả về dạng `\\?\C:\…`, làm phép kiểm tra phạm vi luôn sai,
  nên trên Windows code cũ **không di chuyển được file nào**.
- **Đường đích do backend tính,** không tin chuỗi từ giao diện. Tên thư mục con được làm sạch (không
  `..`, `/`, `\`, ký tự cấm).
- **Hoàn tác không bị mất.** Code cũ ghi đè nhật ký sau mỗi lần sắp xếp, nên chỉ hoàn tác được lần
  cuối và xoá nhật ký kể cả khi trả file thất bại. Code mới **cộng dồn** nhật ký; khi hoàn tác thì
  **không ghi đè** file mới ở chỗ cũ, giữ lại các mục chưa trả được để thử lại, và xoá các thư mục
  con đã rỗng.
- **Index đi theo file:** di chuyển file bằng Sắp xếp sẽ cập nhật đường dẫn trong index, không phải
  index lại (embedding) từ đầu.

Kiểm chứng: 8 unit test Rust cho `cleaner.rs` (trùng lặp khác phần giữa, hard link, symlink loop,
thư viện Photos/.app, tên thư mục độc hại, hoàn tác cộng dồn, không ghi đè khi hoàn tác, đường dẫn
Windows), cùng với `svelte-check` và `vite build`.
