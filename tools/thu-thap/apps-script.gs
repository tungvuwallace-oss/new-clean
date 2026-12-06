/**
 * BIZZTALK — máy nhận thống kê ẩn danh + góp ý, miễn phí, bằng Google Sheets.
 * Cách cài: xem THU-THAP-DU-LIEU.md ở thư mục gốc của mã nguồn.
 *
 * Ghi mỗi sự kiện thành một dòng ở trang "events", mỗi góp ý ở trang "feedback".
 * KHÔNG lưu địa chỉ IP (Apps Script cũng không cho script thấy IP người gửi).
 */
const MAX_EVENTS_PER_BATCH = 300;
const CODE = /^[A-Za-z0-9_.:-]{1,40}$/;

function doPost(e) {
  let body;
  try {
    body = JSON.parse(e.postData.contents);
  } catch (err) {
    return out_("bad json");
  }
  if (!body || body.v !== 1 || typeof body.id !== "string" || !CODE.test(body.id)) return out_("bad shape");
  const ss = SpreadsheetApp.getActiveSpreadsheet();
  const now = new Date();
  if (body.kind === "events" && Array.isArray(body.events)) {
    const sh = sheet_(ss, "events", ["nhan_luc", "ma_an_danh", "phien", "phien_ban", "ban", "he_dieu_hanh", "muc", "su_kien", "thoi_diem", "chi_tiet"]);
    const rows = body.events.slice(0, MAX_EVENTS_PER_BATCH)
      .filter((ev) => ev && CODE.test(String(ev.e)))
      .map((ev) => [now, body.id, String(body.sess || ""), String(body.app || ""), String(body.flavor || ""), String(body.os || ""), String(body.level || ""), ev.e, new Date((Number(ev.t) || 0) * 1000), JSON.stringify(ev.p || {})]);
    if (rows.length) sh.getRange(sh.getLastRow() + 1, 1, rows.length, rows[0].length).setValues(rows);
    return out_("ok " + rows.length);
  }
  if (body.kind === "feedback" && typeof body.text === "string") {
    const sh = sheet_(ss, "feedback", ["nhan_luc", "ma_an_danh", "loai", "noi_dung", "phien_ban", "ban", "he_dieu_hanh"]);
    sh.appendRow([now, body.id, String(body.cat || ""), body.text.slice(0, 4000), String(body.app || ""), String(body.flavor || ""), String(body.os || "")]);
    return out_("ok");
  }
  return out_("unknown kind");
}

function sheet_(ss, name, header) {
  let sh = ss.getSheetByName(name);
  if (!sh) {
    sh = ss.insertSheet(name);
    sh.appendRow(header);
    sh.setFrozenRows(1);
  }
  return sh;
}

function out_(msg) {
  return ContentService.createTextOutput(msg).setMimeType(ContentService.MimeType.TEXT);
}

/** Chạy tay (hoặc đặt lịch hằng ngày): xoá sự kiện cũ hơn 13 tháng — không giữ dữ liệu lâu hơn cần thiết. */
function xoaDuLieuCu() {
  const sh = SpreadsheetApp.getActiveSpreadsheet().getSheetByName("events");
  if (!sh || sh.getLastRow() < 2) return;
  const cutoff = new Date(Date.now() - 395 * 86400000);
  const vals = sh.getRange(2, 1, sh.getLastRow() - 1, 1).getValues();
  let n = 0;
  while (n < vals.length && vals[n][0] < cutoff) n++;
  if (n) sh.deleteRows(2, n);
}
