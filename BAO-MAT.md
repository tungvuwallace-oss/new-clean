# Bảo mật của BIZZTALK

BIZZTALK làm việc với giấy tờ quan trọng (CCCD, sao kê, hợp đồng, hoá đơn), nên nguyên tắc là: **dữ liệu ở trên máy bạn, app chỉ được làm đúng việc cần làm, và mọi thứ nhạy cảm được khoá.**

## 1. Dữ liệu đi đâu?

| Việc | Có ra Internet không? |
|---|---|
| Dọn dẹp, sắp xếp, công cụ PDF/ảnh, tìm file | **Không.** Chạy hoàn toàn trên máy. |
| Hỏi tài liệu bằng AI (bản Đầy đủ) | **Không.** AI (Ollama) chạy ngay trên máy. |
| Chế độ nâng cao (API key riêng của bạn) | **Có, chỉ khi bạn bật**, và app **hỏi lại trước MỖI lần gửi**, cho xem trước sẽ gửi gì. |
| Chuyển file điện thoại ↔ máy tính | Chỉ trong Wi-Fi nhà bạn, không qua Internet. |
| Kiểm tra / tải bản mới | Tối đa mỗi ngày một lần, chỉ hỏi GitHub "bản mới nhất là số mấy", không gửi gì về bạn (tắt được trong Cài đặt). Bản mới chỉ được cài khi **đúng chữ ký** của BIZZTALK. |
| Thống kê ẩn danh "Giúp cải thiện BIZZTALK" | **Tắt sẵn.** Chỉ gửi khi bạn đồng ý; chỉ gồm số đếm và mã tính năng, **không bao giờ** có tên file, nội dung, câu hỏi hay thông tin cá nhân. Xem / xoá / tắt trong Cài đặt. |
| Góp ý | Chỉ khi bạn tự viết và bấm Gửi. |
| Tải mô hình AI / Ollama lần đầu | Tải từ ollama.com, huggingface.co qua HTTPS. |

BIZZTALK không có tài khoản, không có quảng cáo, không bán dữ liệu. Thống kê sử dụng chỉ thu khi bạn đồng ý — chi tiết từng loại dữ liệu và cách kiểm soát ở `THU-THAP-DU-LIEU.md`.

## 2. Những gì app đã làm để bảo vệ bạn

**Giao diện app (chống mã độc chèn vào)**
- Chính sách nội dung (CSP) nghiêm: chỉ chạy mã của chính app, không tải script từ ngoài, không nhúng trang web lạ. Chỉ được kết nối tới phần lõi của app và GitHub (kiểm tra bản mới).
- Giao diện **không đọc được** các thư mục bí mật trên máy: khoá SSH, Keychain, mật khẩu trình duyệt, Credential Manager, thư mục cài đặt của chính app (nơi có API key), két sắt, các file khoá (.pem, .key, .kdbx…).
- App **không bao giờ chạy chương trình** thay bạn: bấm mở file .exe, .app, .bat, .sh, .dmg, .msi, .lnk… thì app chỉ mở thư mục chứa file. Liên kết ngoài chỉ mở được trang `https://` và trang Cài đặt của hệ điều hành.

**Két sắt**
- Mã hoá bằng Argon2id (64 MB, 3 vòng) + XChaCha20-Poly1305: các thuật toán chuẩn, dùng thư viện đã được kiểm định, không tự chế. Tên file trong két cũng được mã hoá.
- **Chặn mật khẩu yếu:** dưới 8 ký tự, 12345678, abcdefgh, một ký tự lặp lại, mật khẩu phổ biến (matkhau, anhyeuem, iloveyou, 66668888…), trông như số điện thoại, hoặc toàn số mà dưới 10 chữ số.
- **Chống dò mật khẩu:** sau 5 lần sai, mỗi lần sai tiếp phải đợi lâu hơn (30 giây, 1 phút… tối đa 15 phút).
- **Tự khoá:** sau 5 phút không dùng, khi rời màn hình két, hoặc khi cửa sổ ẩn xuống khay. Khoá giải mã bị xoá khỏi bộ nhớ ngay khi khoá két.
- Không có "quên mật khẩu": không ai, kể cả BIZZTALK, mở được két nếu không có mật khẩu.

**API key của chế độ nâng cao**
- Cất trong **kho mật khẩu của hệ điều hành** (Keychain trên Mac, Credential Manager trên Windows), được mã hoá bằng tài khoản đăng nhập máy. Key cũ ở dạng file được tự chuyển vào kho này.
- Giao diện app không bao giờ thấy key. Key không bao giờ đi theo sang dịch vụ khác khi bạn đổi địa chỉ API.
- Chỉ gửi qua `https://` (trừ máy chủ AI chạy ngay trên máy này).
- Không bao giờ nằm trong bản sao lưu.

**Chuyển file qua Wi-Fi**
- Địa chỉ có mã ngẫu nhiên 128-bit (không đoán được); so mã theo cách không lộ thông tin qua thời gian phản hồi; một thiết bị đoán sai 20 lần sẽ bị bỏ qua.
- Chỉ trả lời thiết bị trong mạng nội bộ; tự tắt sau 15 phút không dùng.
- **Không nhận file chương trình / cài đặt / có macro** (.exe, .apk, .bat, .sh, .dmg, .docm, .xlsm…).
- Trang trên điện thoại có header bảo mật đầy đủ (CSP có nonce, nosniff, no-referrer, không lưu cache, không cho nhúng).
- Chỉ tải về được đúng những file bạn chọn chia sẻ.

**Sao lưu**
- Không bao giờ chứa API key.
- **Tuỳ chọn đặt mật khẩu** (file `.bizztalk`): mã hoá toàn bộ giống két sắt. Nên bật khi chép sang USB hay lưu trên mạng.
- Khôi phục chỉ nhận đúng các file cài đặt của app (chặn đường dẫn kiểu `../`), và luôn tự sao lưu dữ liệu hiện tại trước.

**Tải phần mềm**
- Mac: Ollama tải về phải có **chữ ký Developer ID hợp lệ và được Apple kiểm duyệt (notarized)**, nếu không app huỷ cài.
- Windows: `ollama.exe` có chữ ký bị sai/bị sửa, hoặc ký bởi người khác Ollama, thì app huỷ cài.
- Các chương trình khác (LibreOffice, Ghostscript, PowerShell, OCR của hệ điều hành) được gọi với đường dẫn file truyền riêng thành tham số, không ghép vào câu lệnh, nên tên file lạ không thể biến thành lệnh.

**Báo lỗi**
- "Sao chép thông tin để báo lỗi" tự che tên người dùng trong đường dẫn và các chuỗi giống API key trước khi bạn dán đi.

**Tự cập nhật**
- Gói cập nhật được ký bằng khoá riêng của dự án. Khoá công khai nằm sẵn trong app, nên file sai chữ ký (bị tráo, bị sửa) bị **từ chối, không cài**.
- Chỉ tải qua HTTPS từ trang phát hành GitHub. Chỉ cài bản **mới hơn** bản đang dùng.
- Giao diện app không có quyền gọi trình cập nhật trực tiếp; chỉ phần lõi làm việc này. Chi tiết ở `CAP-NHAT.md`.

**Bản phát hành**
- Build trên máy chủ GitHub từ đúng mã nguồn; cài thư viện đúng phiên bản đã khoá (`npm ci`).
- Kèm `SHA256SUMS.txt` và **chứng nhận nguồn gốc** (build provenance) để kiểm tra file không bị sửa. Xem `GHI-CHU-PHAT-HANH.md`.

## 3. Bạn nên làm thêm (rất khuyến nghị)

Mở **Cài đặt → Kiểm tra bảo mật → Kiểm tra ngay**: app xem giúp ổ đĩa đã mã hoá chưa, có giấy tờ nhạy cảm nằm lung tung không, két sắt, lần sao lưu gần nhất, có bản mới không — mỗi mục có nút làm ngay. Chỉ xem, không thay đổi gì trên máy.

1. **Bật mã hoá ổ đĩa:** Mac: *Cài đặt hệ thống → Quyền riêng tư & Bảo mật → FileVault → Bật*. Windows: *Cài đặt → Quyền riêng tư & bảo mật → Mã hoá thiết bị* (hoặc BitLocker). Chỉ mục tìm kiếm, tóm tắt tài liệu và lịch sử hỏi đáp nằm trong thư mục của app **không** mã hoá riêng; FileVault/BitLocker bảo vệ chúng khi mất máy.
2. Đặt mật khẩu đăng nhập máy và tự khoá màn hình.
3. Chỉ tải BIZZTALK từ trang Releases chính thức; đối chiếu `SHA256SUMS.txt` nếu cần.
4. Giấy tờ thật sự quan trọng (CCCD, hộ chiếu, sao kê) → cất vào **Két sắt**, rồi dọn Thùng rác.
5. Sao lưu sang USB → bật **Đặt mật khẩu cho bản sao lưu**.

## 4. Giới hạn (nói thật)

- App **chưa có chữ ký** của Apple/Microsoft (cần tài khoản trả phí). Vì vậy máy sẽ cảnh báo khi mở lần đầu; hãy kiểm tra mã SHA-256.
- Chuyển file qua Wi-Fi dùng HTTP trong mạng nội bộ (điện thoại không tin chứng chỉ tự ký). Mã 128-bit chặn người lạ, nhưng **không nên dùng trên Wi-Fi công cộng** (quán cà phê, sân bay).
- Mã độc đã chiếm quyền máy tính của bạn thì không app nào bảo vệ được; két sắt chỉ an toàn khi đang khoá.
- Trên Windows, nếu `ollama.exe` tải về không có chữ ký số, app dựa vào kết nối HTTPS tới ollama.com.

## 5. Báo lỗi bảo mật

Thấy lỗ hổng? Vui lòng báo riêng cho nhóm phát triển (không đăng công khai) qua mục *Security → Report a vulnerability* trên trang GitHub của dự án. Chúng tôi sẽ phản hồi và sửa sớm nhất có thể.
