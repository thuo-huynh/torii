// Study lists: made in the library, studied one Source after another, or read from a YouTube playlist.
import { act, fireEvent, screen, within } from "@testing-library/react";
import { expect, test } from "vitest";
import type { ListEntry, ListView, StudyList } from "../src/types";
import { fails, openApp } from "./app";
import { home, item, study } from "./fixtures";

const source = (id: number, title: string, more = {}): ListEntry => {
  const s = item({ id, title, progressIdx: null, lastStudiedAt: null, ...more });
  return { id: id * 10, source: s, videoId: null, title, durationMs: s.durationMs, finished: s.finished };
};
const video = (n: number): ListEntry => ({ id: n * 10, source: null, videoId: `aaaaaaaaaa${n}`, title: `第${n}回`, durationMs: 60_000, finished: false });
const view = (more: Partial<ListView> = {}): ListView => ({ id: 5, name: "N3", playlist: false, readAt: null, entries: [source(1, "A", { finished: true }), source(2, "B"), source(3, "C")], ...more });
const list = (more: Partial<StudyList> = {}): StudyList => ({ id: 5, name: "N3", total: 3, finished: 1, playlist: false, has: false, ...more });
const order = () => within(screen.getByRole("list", { name: "Các bài trong danh sách" })).getAllByRole("listitem").map((r) => r.querySelector("b")!.textContent);
const PLAYLIST = "https://www.youtube.com/playlist?list=PLabc";

test("Thư viện chuyển sang danh sách học, tạo danh sách mới rồi mở nó", async () => {
  const { user, calls } = await openApp("#/library", { study_lists: [list()], add_study_list: 5, study_list: view({ entries: [] }) });
  await user.click(screen.getByRole("radio", { name: "Danh sách học" }));
  expect(location.hash).toBe("#/lists");
  expect(await screen.findByText("Xong 1 / 3")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Danh sách mới" }));
  await user.type(screen.getByRole("textbox", { name: "Tên danh sách" }), "Du lịch{Enter}");
  expect(calls("add_study_list")).toEqual([{ name: "Du lịch" }]);
  expect(location.hash).toBe("#/lists/5");
  expect(await screen.findByText("Danh sách này chưa có bài nào")).toBeTruthy();
});

test("thêm bài từ Thư viện: danh sách đã có bài thì không bấm được, tạo mới được ngay tại chỗ", async () => {
  const { user, calls } = await openApp("#/library", { study_lists: [list({ has: true }), list({ id: 6, name: "Du lịch" })], add_study_list: 7, add_to_study_list: true });
  const add = () => user.click(screen.getByRole("button", { name: "Thêm 京都の古いお寺 vào danh sách học" }));
  await add();
  expect(calls("study_lists")).toEqual([{ sourceId: 1 }]);
  expect(screen.getByRole("button", { name: /N3.*Đã có bài này/ })).toHaveProperty("disabled", true);
  await user.click(screen.getByRole("button", { name: /Du lịch/ }));
  expect(await screen.findByText("Đã thêm vào Du lịch")).toBeTruthy();
  await add();
  await user.type(screen.getByRole("textbox", { name: "Danh sách mới" }), "Mới{Enter}");
  expect(calls("add_to_study_list")).toEqual([{ listId: 6, sourceId: 1 }, { listId: 7, sourceId: 1 }]);
});

test("Học tiếp mở bài đầu tiên chưa xong và giữ danh sách trong địa chỉ", async () => {
  await openApp("#/lists/5", { study_list: view() });
  expect(screen.getByText("Xong 1 / 3 bài")).toBeTruthy();
  expect(screen.getByRole("link", { name: "Học tiếp" })).toHaveProperty("hash", "#/study/2/0/5");
});

test("đổi thứ tự bằng bàn phím: lưu lại, nói vị trí mới và giữ con trỏ ở bài đó", async () => {
  const { user, calls } = await openApp("#/lists/5", { study_list: view() });
  screen.getByRole("button", { name: /Đổi vị trí A/ }).focus();
  await user.keyboard("{ArrowDown}");
  expect(order()).toEqual(["B", "A", "C"]);
  expect(calls("order_study_list")).toEqual([{ id: 5, entries: [20, 10, 30] }]);
  expect(screen.getByText("A: vị trí 2 / 3")).toBeTruthy();
  await act(async () => void (await new Promise(requestAnimationFrame)));
  expect(document.activeElement).toBe(screen.getByRole("button", { name: /Đổi vị trí A/ }));
  await user.keyboard("{ArrowDown}{ArrowDown}");
  expect(order()).toEqual(["B", "C", "A"]);
});

test("kéo một bài xuống dưới: chỉ lưu khi thả", async () => {
  const { calls } = await openApp("#/lists/5", { study_list: view() });
  const rows = screen.getByRole("list", { name: "Các bài trong danh sách" });
  // jsdom lays nothing out: each row is 100 px high.
  [...rows.children].forEach((r) => (r.getBoundingClientRect = () => ({ top: [...rows.children].indexOf(r) * 100, height: 100 }) as DOMRect));
  const grip = screen.getByRole("button", { name: /Đổi vị trí A/ });
  // It knows no pressed pointer to capture either.
  grip.setPointerCapture = () => {};
  fireEvent.pointerDown(grip, { clientY: 50 });
  fireEvent.pointerMove(grip, { clientY: 260 });
  expect(order()).toEqual(["B", "C", "A"]);
  expect(calls("order_study_list")).toEqual([]);
  fireEvent.pointerUp(grip);
  expect(calls("order_study_list")).toEqual([{ id: 5, entries: [20, 30, 10] }]);
});

test("bỏ một bài khỏi danh sách thì hoàn tác được", async () => {
  const { user, calls } = await openApp("#/lists/5", { study_list: view() });
  await user.click(screen.getByRole("button", { name: "Bỏ B khỏi danh sách" }));
  await user.click(await screen.findByRole("button", { name: "Hoàn tác" }));
  expect(calls("set_entry_removed")).toEqual([{ id: 20, removed: true }, { id: 20, removed: false }]);
});

test("đổi tên và xoá danh sách; xoá thì nói các bài vẫn còn", async () => {
  const { user, calls } = await openApp("#/lists/5", { study_list: view(), study_lists: [] });
  await user.click(screen.getByRole("button", { name: "Đổi tên" }));
  const name = screen.getByRole("textbox", { name: "Tên danh sách" });
  await user.clear(name);
  await user.type(name, "N2{Enter}");
  expect(calls("rename_study_list")).toEqual([{ id: 5, name: "N2" }]);
  await user.click(screen.getByRole("button", { name: "Xoá danh sách" }));
  expect(screen.getByText(/tiến độ và từ đã lưu vẫn còn/)).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Xoá" }));
  expect(calls("delete_study_list")).toEqual([{ id: 5 }]);
  expect(location.hash).toBe("#/lists");
});

test("Bài tiếp theo chỉ hiện ở câu cuối của bài mở từ danh sách, và không tự chuyển", async () => {
  const next_in_list = { listId: 5, list: "N3", entry: source(2, "B") };
  const { user, calls } = await openApp("#/study/1/12/5", { next_in_list });
  expect(calls("use_study_list")).toEqual([{ id: 5 }]);
  expect(screen.getByRole("link", { name: "Quay lại danh sách học" })).toHaveProperty("hash", "#/lists/5");
  expect(screen.queryByText(/Bài tiếp theo/)).toBeNull();
  await user.click(screen.getByRole("button", { name: "Câu sau" }));
  expect(await screen.findByRole("link", { name: /Bài tiếp theo/ })).toHaveProperty("hash", "#/study/2/0/5");
  expect(location.hash).toBe("#/study/1/12/5");
});

test("mở bài từ Thư viện thì tới câu cuối không mời bài kế", async () => {
  const { calls } = await openApp("#/study/1/13");
  expect(calls("next_in_list")).toEqual([]);
});

test("xong bài cuối cùng thì nói đã học hết danh sách", async () => {
  await openApp("#/study/1/13/5", { next_in_list: { listId: 5, list: "N3", entry: null } });
  expect(await screen.findByText("Bạn đã học hết danh sách N3")).toBeTruthy();
});

test("bài kế là video của playlist thì chỉ hỏi YouTube sau khi bấm", async () => {
  const { user, calls } = await openApp("#/study/1/13/5", { next_in_list: { listId: 5, list: "N3", entry: video(2) }, add_youtube: 9, study: ({ id }: { id: number }) => study({ id }) });
  const go = await screen.findByRole("button", { name: /Bài tiếp theo/ });
  expect(calls("add_youtube")).toEqual([]);
  await user.click(go);
  expect(calls("add_youtube")).toEqual([{ link: "https://www.youtube.com/watch?v=aaaaaaaaaa2" }]);
  expect(location.hash).toBe("#/study/9/0/5");
});

test("Trang chủ mời bài kế và vẫn mở lại được bài vừa xong", async () => {
  await openApp("#/home", { home: home({ library: [item({ finished: true, progressIdx: 2 })], next: { listId: 5, list: "N3", entry: source(2, "B") } }) });
  const now = within(screen.getByRole("region", { name: "Học tiếp" }));
  expect(now.getByRole("link", { name: "Bài tiếp theo" })).toHaveProperty("hash", "#/study/2/0/5");
  expect(now.getByText(/Bài kế trong danh sách N3/)).toBeTruthy();
  expect(now.getByRole("link", { name: "Mở lại bài này" })).toBeTruthy();
});

test("dán link playlist thì mở danh sách; video nào bấm học mới được chuẩn bị", async () => {
  const { user, calls } = await openApp("#/home", { add_playlist: { listId: 5, added: 2, cutFrom: 812 }, study_list: view({ playlist: true, readAt: "2026-12-30T02:00:00Z", entries: [video(1), video(2)] }), add_youtube: 9 });
  await user.type(screen.getByRole("textbox", { name: "Link YouTube" }), `${PLAYLIST}{Enter}`);
  expect(calls("add_playlist")).toEqual([{ link: PLAYLIST }]);
  expect(location.hash).toBe("#/lists/5");
  expect(await screen.findByText(/có 812 video, Torii lấy 500 video đầu/)).toBeTruthy();
  expect(calls("add_youtube")).toEqual([]);
  await user.click(screen.getByRole("button", { name: "Học 第2回" }));
  expect(calls("add_youtube")).toEqual([{ link: "https://www.youtube.com/watch?v=aaaaaaaaaa2" }]);
  expect(location.hash).toBe("#/study/9/0/5");
});

test("playlist không đọc được thì báo ngay dưới ô nhập", async () => {
  const { user } = await openApp("#/library", { add_playlist: fails("Không mở được playlist này.") });
  await user.type(screen.getByRole("textbox", { name: "Link YouTube" }), `${PLAYLIST}{Enter}`);
  expect((await screen.findByRole("alert")).textContent).toBe("Không mở được playlist này.");
});

test("link video kèm playlist: mở video trước, thêm playlist chỉ khi đồng ý", async () => {
  const { user, calls } = await openApp("#/home", { add_youtube: 9, add_playlist: { listId: 5, added: 3, cutFrom: null }, study_list: view() });
  await user.type(screen.getByRole("textbox", { name: "Link YouTube" }), "https://www.youtube.com/watch?v=aaaaaaaaaa1&list=PLabc{Enter}");
  expect(location.hash).toBe("#/study/9");
  expect(calls("add_playlist")).toEqual([]);
  await user.click(await screen.findByRole("button", { name: "Thêm playlist" }));
  expect(calls("add_playlist")).toHaveLength(1);
  expect(location.hash).toBe("#/lists/5");
  expect(screen.queryByRole("button", { name: "Thêm playlist" })).toBeNull();
});

test("link video kèm Mix của YouTube thì không mời thêm playlist", async () => {
  const { user } = await openApp("#/home", { add_youtube: 9 });
  await user.type(screen.getByRole("textbox", { name: "Link YouTube" }), "https://www.youtube.com/watch?v=aaaaaaaaaa1&list=RDaaaaaaaaaa1{Enter}");
  expect(location.hash).toBe("#/study/9");
  expect(screen.queryByRole("button", { name: "Thêm playlist" })).toBeNull();
});

test("Cập nhật playlist: lỗi thì danh sách còn nguyên và thử lại được", async () => {
  let limited = true;
  const { user } = await openApp("#/lists/5", {
    study_list: view({ playlist: true, readAt: "2026-12-30T02:00:00Z" }),
    update_playlist: () => {
      if (limited) throw "YouTube đang tạm giới hạn mạng của bạn.";
      return { listId: 5, added: 2, cutFrom: null };
    },
  });
  await user.click(screen.getByRole("button", { name: "Cập nhật" }));
  expect((await screen.findByRole("alert")).textContent).toMatch(/tạm giới hạn/);
  expect(order()).toEqual(["A", "B", "C"]);
  limited = false;
  await user.click(screen.getByRole("button", { name: "Thử lại" }));
  expect(await screen.findByText("Đã thêm 2 video mới vào cuối danh sách")).toBeTruthy();
  expect(screen.queryByRole("alert")).toBeNull();
});
