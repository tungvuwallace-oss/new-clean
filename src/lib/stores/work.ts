// Local AI step 3: workspaces + quick office actions (pure helpers, tested by
// npm run test:work). Task runners live in worktasks.ts.

export type WsKind = "chung" | "mon_hoc" | "luan_an" | "du_an" | "van_phong";
export type ActionId = "tom_tat" | "trich_bang" | "so_sanh" | "bien_ban" | "soan_van_ban" | "ghi_am" | "chep_loi" | "dan_y" | "the_nho" | "trac_nghiem" | "thu_vien" | "tom_tat_bai_bao" | "tong_quan";

export const WS_KINDS: { id: WsKind; icon: string; label: string; hint: string }[] = [
  { id: "chung", icon: "📁", label: "Chung", hint: "Tài liệu cá nhân, giấy tờ gia đình" },
  { id: "mon_hoc", icon: "📚", label: "Môn học", hint: "Giáo trình, bài giảng, đề cương" },
  { id: "luan_an", icon: "🎓", label: "Luận văn / nghiên cứu", hint: "Bài báo, tài liệu tham khảo, số liệu" },
  { id: "du_an", icon: "🗂️", label: "Dự án", hint: "Kế hoạch, báo cáo, hợp đồng của dự án" },
  { id: "van_phong", icon: "💼", label: "Văn phòng", hint: "Công văn, hợp đồng, biên bản, hoá đơn" },
];

/** One line telling the model who it is helping (sent as context, never evidence). */
export function roleHint(kind: string): string {
  switch (kind) {
    case "mon_hoc":
      return "Bối cảnh: người dùng là sinh viên/học sinh đang học môn này — giải thích dễ hiểu, có ví dụ, nêu khái niệm chính.";
    case "luan_an":
      return "Bối cảnh: người dùng đang làm luận văn/nghiên cứu — trả lời chặt chẽ, phân biệt dữ kiện với nhận định của tác giả, luôn ghi nguồn và trang (theo cách trích dẫn được hướng dẫn nếu có); khi nhiều nguồn nói khác nhau thì nêu rõ từng nguồn.";
    case "du_an":
      return "Bối cảnh: người dùng đang quản lý một dự án — chú ý mốc thời gian, việc cần làm, người phụ trách, chi phí.";
    case "van_phong":
      return "Bối cảnh: người dùng làm việc văn phòng tại Việt Nam — văn phong hành chính, chú ý số hiệu, ngày, số tiền, thời hạn.";
    default:
      return "";
  }
}

export const ACTIONS: Record<ActionId, { icon: string; label: string; desc: string; ai: boolean }> = {
  tom_tat: { icon: "📝", label: "Tóm tắt", desc: "Ý chính, con số, việc cần làm", ai: true },
  trich_bang: { icon: "📊", label: "Trích bảng ra Excel", desc: "Lấy số liệu, danh sách thành bảng", ai: true },
  so_sanh: { icon: "🔍", label: "So sánh 2 bản", desc: "Hợp đồng/văn bản sửa những điều gì", ai: false },
  bien_ban: { icon: "🗒️", label: "Biên bản họp", desc: "Từ ghi chú hoặc bản ghi cuộc họp", ai: true },
  soan_van_ban: { icon: "✉️", label: "Soạn văn bản", desc: "Đơn, công văn, email, tờ trình…", ai: true },
  ghi_am: { icon: "🔴", label: "Ghi âm", desc: "Bài giảng, cuộc họp — lưu ngay vào máy", ai: false },
  chep_loi: { icon: "🎙️", label: "Chép lời ghi âm", desc: "File ghi âm thành chữ, có mốc thời gian", ai: true },
  dan_y: { icon: "🧭", label: "Đề cương ôn tập", desc: "Dàn ý, khái niệm, câu hỏi tự kiểm tra", ai: true },
  the_nho: { icon: "🃏", label: "Thẻ ghi nhớ", desc: "Flashcard ôn ngắt quãng, xuất Quizlet", ai: true },
  trac_nghiem: { icon: "✅", label: "Câu hỏi trắc nghiệm", desc: "Tự kiểm tra, chấm điểm thang 10", ai: true },
  thu_vien: { icon: "📚", label: "Thư viện & trích dẫn", desc: "Tác giả, năm, DOI — APA, IEEE, chuẩn luận văn VN", ai: false },
  tom_tat_bai_bao: { icon: "🔬", label: "Tóm tắt bài nghiên cứu", desc: "Mục tiêu, phương pháp, dữ liệu, kết quả, hạn chế", ai: true },
  tong_quan: { icon: "📑", label: "Bảng tổng quan tài liệu", desc: "So sánh các nghiên cứu, xuất Excel", ai: false },
};

/** Quick actions in the order that suits the workspace. */
export function actionsFor(kind: string, aiOn: boolean): ActionId[] {
  const order: Record<string, ActionId[]> = {
    van_phong: ["soan_van_ban", "bien_ban", "ghi_am", "chep_loi", "so_sanh", "trich_bang", "tom_tat"],
    du_an: ["bien_ban", "ghi_am", "chep_loi", "tom_tat", "trich_bang", "so_sanh", "soan_van_ban"],
    mon_hoc: ["ghi_am", "chep_loi", "dan_y", "the_nho", "trac_nghiem", "tom_tat", "trich_bang", "so_sanh"],
    luan_an: ["thu_vien", "tom_tat_bai_bao", "tong_quan", "tom_tat", "trich_bang", "so_sanh", "dan_y", "the_nho", "ghi_am", "chep_loi"],
  };
  const all: ActionId[] = ["tom_tat", "ghi_am", "chep_loi", "soan_van_ban", "so_sanh", "trich_bang", "dan_y", "the_nho", "trac_nghiem", "bien_ban"];
  return (order[kind] ?? all).filter((a) => aiOn || !ACTIONS[a].ai);
}

/** Templates offered by "Soạn văn bản" (ids match llm::DRAFT_KINDS). */
export const DRAFT_TEMPLATES: { id: string; label: string; ph: string }[] = [
  { id: "don_xin_nghi", label: "Đơn xin nghỉ phép", ph: "VD: Nguyễn Văn An, phòng Kế toán, nghỉ 3 ngày từ 10/12 đến 12/12 vì việc gia đình, bàn giao cho chị Lan" },
  { id: "email", label: "Email công việc", ph: "VD: gửi anh Minh bên đối tác, xin lùi hạn giao hàng sang 20/12 vì thiếu vật tư" },
  { id: "cong_van", label: "Công văn (NĐ 30/2020)", ph: "VD: Công ty ABC gửi UBND phường X đề nghị cấp phép sửa chữa mặt tiền" },
  { id: "to_trinh", label: "Tờ trình đề xuất", ph: "VD: đề xuất mua 5 máy tính cho phòng Kinh doanh, khoảng 75.000.000 đồng" },
  { id: "thong_bao", label: "Thông báo nội bộ", ph: "VD: lịch nghỉ Tết từ 14/2 đến 22/2, trực Tết theo phân công" },
  { id: "giay_uy_quyen", label: "Giấy uỷ quyền", ph: "VD: tôi uỷ quyền cho em trai nhận hồ sơ tại phường" },
  { id: "thu_xin_viec", label: "Thư xin việc", ph: "VD: ứng tuyển kế toán tổng hợp, 3 năm kinh nghiệm, biết MISA" },
  { id: "bien_ban_hop", label: "Biên bản họp", ph: "Dán ghi chú cuộc họp: ai dự, bàn gì, kết luận, ai làm gì, hạn nào" },
];

/** Table → Markdown (shown in chat, copyable into notes). */
export function tableToMarkdown(rows: string[][]): string {
  if (!rows.length) return "";
  const esc = (c: string) => c.replace(/\|/g, "/").replace(/\s+/g, " ").trim();
  const head = `| ${rows[0].map(esc).join(" | ")} |`;
  const sep = `|${rows[0].map(() => "---").join("|")}|`;
  return [head, sep, ...rows.slice(1).map((r) => `| ${r.map(esc).join(" | ")} |`)].join("\n");
}

/** Short file-safe title from the first "# " line of a draft (fallback given). */
export function draftTitle(text: string, fallback: string): string {
  const m = text.match(/^#\s+(.+)$/m);
  const t = (m ? m[1] : fallback).replace(/\*\*/g, "").trim();
  const nice = t.charAt(0) + t.slice(1).toLowerCase();
  const d = new Date();
  return `${nice} ${String(d.getDate()).padStart(2, "0")}-${String(d.getMonth() + 1).padStart(2, "0")}-${d.getFullYear()}`;
}

/** Plain-language summary of a diff for the chat bubble header. */
export function changeCount(ch: { kind: string }[]): string {
  const n = (k: string) => ch.filter((c) => c.kind === k).length;
  if (!ch.length) return "Hai bản giống nhau về nội dung (chỉ khác cách xuống dòng, nếu có).";
  const parts = [n("sua") && `${n("sua")} chỗ sửa`, n("them") && `${n("them")} chỗ thêm`, n("bo") && `${n("bo")} chỗ bỏ`].filter(Boolean);
  return `Bản mới có ${parts.join(", ")}.`;
}
