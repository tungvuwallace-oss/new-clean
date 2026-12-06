# BIZZTALK — Lộ trình tính năng (Lite / Full)

_Lập 2026-12-03. Nguyên tắc chia bản: **Lite = mọi thứ không cần AI** (nhẹ, chạy mọi máy).
**Full = Lite + phần cần AI / mô hình nặng** (OCR, giọng nói, hiểu câu tự do)._

Định vị: **"Trợ lý giấy tờ & file cho người Việt — an toàn vì không rời khỏi máy."**

| Đợt | Tính năng | Lite | Full thêm | Trạng thái |
|---|---|---|---|---|
| 1 | **Đóng dấu bản sao giấy tờ** (chữ chéo mờ lặp lại trên ảnh/PDF, vd "Chỉ dùng để nộp hồ sơ tại …") | ✓ | | xong |
| 1 | **Hồ sơ nộp online**: ảnh chụp giấy tờ → tự cắt mép, làm nét/tăng tương phản → gộp PDF (kèm PDF có sẵn) → tuỳ chọn đóng dấu → **nén về dưới X MB** | ✓ | Tự đặt tên file theo nội dung (OCR) | xong |
| 1 | **Nén PDF/ảnh về dung lượng mục tiêu** ("dưới 2 MB") — nén lại ảnh bên trong PDF bằng Rust thuần, Ghostscript nếu có | ✓ | | xong |
| 1 | **Đọc ảnh HEIC (iPhone)** — macOS dùng `sips` có sẵn; Windows qua codec HEIF của hệ thống (Windows chưa kiểm trên máy thật) | ✓ | | xong |
| 2 | **Dọn Zalo**: file/ảnh/video đã nhận qua Zalo PC, lọc theo độ cũ, bản trùng — không đụng dữ liệu tin nhắn | ✓ | | xong — Mac đã xác nhận trên máy thật (`~/Library/Application Support/ZaloData/media/<tài khoản>/ZaloDownloads`, mỗi tài khoản một thư mục); Windows còn cần xác nhận |
| 2 | **Lọc ảnh chụp màn hình, ảnh mờ, ảnh tối** để dọn | ✓ | | xong |
| 3 | **Chuyển file điện thoại ↔ máy qua Wi-Fi bằng QR** (máy chạy server tạm trong mạng nội bộ, có mã PIN, tự tắt) | ✓ | | xong |
| 3 | **Két sắt riêng tư**: thư mục mã hoá bằng mật khẩu; tìm file nhạy cảm theo tên/vị trí | ✓ | Nhận diện file nhạy cảm theo **nội dung** (OCR: CCCD, sao kê…) | xong — theo tên và theo nội dung (cả bản Lite: đọc chữ PDF/Word, OCR ảnh bằng OCR có sẵn của máy) |
| 4 | **Hoá đơn điện tử**: đọc XML hoá đơn (chuẩn TCT), đặt tên, xếp theo tháng/nhà cung cấp, xuất Excel tổng hợp | ✓ (XML, PDF/ảnh bằng luật) | AI điền chỗ đọc thiếu | xong (cần thử với hoá đơn PDF/ảnh thật của nhiều nhà cung cấp) |
| 5 | **Nói là làm**: ô lệnh hiểu nhiều câu hơn | ✓ (quy tắc) | **Giọng nói tiếng Việt offline** (Whisper) + hiểu câu tự do bằng AI local | xong (giọng nói cần thử trên máy thật) |
| 6 | **Tìm file nhanh toàn máy** bằng phím tắt (kiểu Everything/Spotlight) | ✓ | Tìm theo nội dung (đã có ở Hỏi tài liệu) | Lite xong (phím tắt toàn máy cần thử trên máy thật) |
| 6 | **Tự cập nhật phiên bản** | ✓ | | cần quyết định nơi đặt bản cập nhật (repo đang private) |
| 6 | **Ký số app** (Apple Developer ID + notarize; chứng chỉ code signing Windows) | ✓ | | **cần tài khoản/chứng chỉ của chủ dự án** |

## Cần chủ dự án cung cấp
- Tài khoản **Apple Developer Program** (99 USD/năm) để mở app trên Mac không cảnh báo.
- **Chứng chỉ code signing Windows** (hết cảnh báo SmartScreen).
- Nơi phát hành bản cập nhật (repo public riêng cho bản phát hành, hoặc máy chủ/tên miền).
- Một máy Windows có **Zalo PC** để xác nhận đường dẫn thư mục Zalo trên Windows (bản Mac đã xác nhận).

## Hướng AI LOCAL (bản Full): trợ lý làm việc trên tài liệu của bạn

Định vị: **trợ lý đọc và xử lý tài liệu riêng tư, chạy trên máy** — không phải "ChatGPT offline". Mô hình
3–14B làm tốt việc *dựa trên tài liệu* (tóm tắt, trích, giải thích, dịch, soạn theo mẫu, hỏi đáp có nguồn);
code lo cấu trúc, AI lo ngôn ngữ. Ba nhóm người dùng: sinh viên, văn phòng, nghiên cứu (đến mức NCS).

| Bước | Nội dung | Trạng thái |
|---|---|---|
| 1 | Nền tảng hỏi đáp: đọc NGUYÊN VĂN tài liệu nhỏ (≤ ~12k ký tự), tóm tắt kiểu chia phần–gộp cho tài liệu dài, nhận diện "tóm tắt / nói về gì" (kể cả 1 tài liệu), đọc cả ẢNH trong phiên, báo rõ ảnh/scan chưa đọc được (thiếu OCR), nhớ hội thoại, câu hỏi nối tiếp, nhiệt độ thấp + seed cố định, cửa sổ ngữ cảnh tự giãn tới 8k, prompt cho phép tổng hợp nhưng cấm bịa | xong |
| 2 | "Hồ sơ tài liệu" tạo khi thêm file (loại giấy tờ, tóm tắt, ngày, các bên, số tiền, số hiệu, thời hạn — chỉ giữ thông tin có thật trong văn bản), hiện ở Xem trước và đưa vào mọi câu trả lời; OCR dùng sẵn của hệ điều hành (macOS Vision, Windows OCR) cho ảnh và PDF scan, Tesseract là dự phòng | xong (OCR macOS/Windows chưa thử trên máy thật) |
| 3 | Không gian làm việc (Chung / Môn học / Luận văn–nghiên cứu / Dự án / Văn phòng: đổi thứ tự việc nhanh + giọng trả lời của AI) + "Việc nhanh": tóm tắt, trích bảng ra Excel (số kiểu Việt Nam thành số thật, số bịa bị để trống), so sánh 2 bản từng điều (máy so chính xác, AI giải thích, xuất Word), biên bản họp từ ghi chú/bản ghi, soạn văn bản theo 8 mẫu (đơn nghỉ phép, công văn NĐ 30/2020, tờ trình, thông báo, giấy uỷ quyền, email, thư xin việc, biên bản) → sửa trực tiếp → lưu Word đúng thể thức | xong (biên bản từ file ghi âm: xong ở bước 4) |
| 4 | Gói sinh viên: **ghi âm ngay trong app** (cả bản Lite; lưu WAV vào Tài liệu/BIZZTALK/Ghi âm, tạm dừng được, mất điện vẫn còn file) → **chép lời tiếng Việt** offline có mốc [phút:giây] (đọc .m4a điện thoại, .mp3, .wav…; bài giảng 2–3 giờ chia đoạn, bỏ đoạn im lặng, lọc câu ảo giác, dừng giữa chừng được) → bản ghi tự thêm vào không gian; **đề cương ôn tập** → Word; **thẻ ghi nhớ** ôn ngắt quãng (1–3–7–16 ngày), lưu Excel / sao chép sang Quizlet; **trắc nghiệm** 4 lựa chọn có giải thích + nguồn, chấm thang 10, in đề Word (đáp án ở cuối); **biên bản họp từ file ghi âm**. Thẻ/câu hỏi không bám tài liệu bị loại | xong (chép lời thật bằng Whisper và chất lượng Ollama chưa thử trên máy thật) |
| 5 | Gói nghiên cứu (không gian “Luận văn / nghiên cứu”): **thư viện & trích dẫn** — máy tự đọc tên bài, tác giả (bỏ PGS.TS., ThS.…), năm, tạp chí, tập/số/trang, DOI từ trang đầu PDF, không cần AI (bản Lite dùng được); AI chỉ điền chỗ còn trống và mọi thông tin phải có trong bài; sửa tay được; 3 kiểu: **chuẩn luận văn Việt Nam** (tài liệu tiếng Việt trước, xếp theo tên, giữ nguyên họ tên), **APA 7**, **IEEE**; sao chép hoặc lưu Word (tên tạp chí/sách in nghiêng, thụt dòng treo); **tóm tắt bài nghiên cứu** 7 mục (vấn đề, mục tiêu, phương pháp, dữ liệu, kết quả, hạn chế, đóng góp) có số trang, bài tiếng Anh tóm tắt bằng tiếng Việt, ý/số không có trong bài bị bỏ; **bảng tổng quan tài liệu** xuất Excel; hỏi đáp trong không gian nghiên cứu ghi nguồn kiểu (Tác giả, năm, tr. n) | xong (chưa đo với Ollama thật; chưa tra DOI trực tuyến — cố ý để chạy offline) |
| 6 | Tìm kiếm lai (từ khoá + vector bge-m3 + xếp hạng lại), mô hình đọc ảnh (Gemma 3 / Qwen2.5-VL), chọn mô hình theo RAM, tích hợp llama.cpp vào app, chế độ nâng cao tuỳ chọn (API key riêng, đồng ý từng lần) | xong phần chính — tìm không dấu + xếp hạng lại (giữ vector E5 hiện có, chưa đổi bge-m3), đọc ảnh qua Ollama, chọn mô hình theo RAM, chế độ nâng cao có hỏi đồng ý từng lần; llama.cpp vẫn chạy qua Ollama (app đã tự cài) |
| — | Bộ 50–100 câu hỏi mẫu / nhóm người dùng để đo đúng, nguồn đúng trang, thời gian trên máy 8 GB | xong bộ đo (`eval/`): 12 tài liệu mẫu, 93 câu, đo tìm kiếm tự động (từ khoá: đúng đoạn hạng 1 90%, top 5 97%); đo vector và câu trả lời AI chạy trên máy có mô hình; chưa đo thời gian trên máy 8 GB |

## App mặc định trên máy (12/2026, bản 1.0.0 — miễn phí)

- **Mở bằng BIZZTALK** từ Finder / File Explorer cho PDF, Word, Excel, PowerPoint, ảnh, zip/7z (đăng ký ở mức "ứng dụng thay thế" — không giành quyền của app mặc định hiện có). Mở xong hiện bảng *"Bạn muốn làm gì với file này?"* chỉ gồm việc hợp với MỌI file đã chọn (hỏi về file, nén PDF, gộp, tách, xoay, đóng dấu bản sao, chuyển PDF, giảm dung lượng ảnh, hồ sơ nộp online, sắp xếp hoá đơn, giải nén, mở thư mục chứa file).
- **Chỉ một cửa sổ:** mở app lần hai (hoặc "Mở bằng" khi app đang chạy) chỉ đưa cửa sổ cũ lên và chuyển file vào.
- **Luôn sẵn sàng** (tắt mặc định): khởi động cùng máy, ẩn dưới khay; nút đóng chỉ ẩn; menu khay có Mở / Tìm file / Thoát.
- **Kiểm tra bản mới** trong Cài đặt → Giới thiệu; workflow phát hành tự build 6 file cài.
- **Cỡ chữ** Vừa / Lớn / Rất lớn cho cả app (phím Ctrl/⌘ + − 0), nhớ giữa các lần mở.
- **Sao lưu & khôi phục** một file .zip (cuộc hỏi đáp, ghi chú, quy tắc, thẻ học, cài đặt; tuỳ chọn kèm dữ liệu đã đọc). Không bao giờ kèm API key. Trước khi khôi phục, dữ liệu hiện tại tự được lưu vào "Sao luu tu dong".
- **Ghi chú và lịch sử hỏi đáp được lưu lại** (trước đây tắt app là mất; giữ 200 tin gần nhất mỗi cuộc, xoá cuộc thì xoá luôn lịch sử).
- **Sao chép thông tin để báo lỗi** (Cài đặt → Giới thiệu): phiên bản, loại máy, trạng thái AI và tối đa 40 lỗi gần đây, sẵn để dán vào Zalo. Tên tài khoản trong đường dẫn thay bằng "~", API key bị che; app không tự gửi đi đâu.
- **Trang chủ:** dòng "Tháng N, BIZZTALK đã giúp bạn: dọn X GB · sắp xếp Y file · Z lần dùng công cụ" (chỉ hiện khi có), và cảnh báo **ổ đĩa sắp đầy** (còn dưới 10% hoặc dưới 10 GB) kèm gợi ý bấm Dọn nhanh.
