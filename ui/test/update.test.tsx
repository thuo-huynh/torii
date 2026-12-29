import { screen, waitFor } from "@testing-library/react";
import { expect, test } from "vitest";
import { fails, openApp } from "./app";

const found = { current: "0.11.1", newest: { version: "0.12.0", size: 18_000_000 }, canInstall: true, installing: false };

test("mở thẻ Cập nhật là tự kiểm tra, đang mới nhất thì nói vậy", async () => {
  const { user, calls } = await openApp("#/settings/update", { check_update: { ...found, newest: null } });
  expect(await screen.findByText("Bạn đang dùng bản mới nhất")).toBeTruthy();
  expect(screen.getByText("Torii 0.11.1")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Kiểm tra lại" }));
  expect(calls("check_update")).toHaveLength(2);
});

test("có bản mới: chỉ cài khi bấm, rồi hiện tiến độ tải", async () => {
  const { user, calls, emit } = await openApp("#/settings/update", { check_update: found, install_update: null });
  expect(await screen.findByText("Có bản 0.12.0")).toBeTruthy();
  expect(calls("install_update")).toEqual([]);
  await user.click(screen.getByRole("button", { name: "Cập nhật" }));
  expect(calls("install_update")).toHaveLength(1);
  await emit("update-progress", { done: 9_000_000, total: 18_000_000 });
  expect(screen.getByRole("progressbar", { name: "Đã tải bản mới" }).getAttribute("aria-valuenow")).toBe("50");
  expect(screen.queryByRole("button", { name: "Cập nhật" })).toBeNull();
  await emit("update-progress", { done: 18_000_000, total: 18_000_000 });
  expect(screen.getByText(/Đang mở bộ cài/)).toBeTruthy();
});

test("tải hỏng thì nói lý do và cho thử lại", async () => {
  const { user, calls, emit } = await openApp("#/settings/update", { check_update: found, install_update: null });
  await user.click(await screen.findByRole("button", { name: "Cập nhật" }));
  await emit("update-failed", "Tải bản mới bị ngắt.");
  expect((await screen.findByRole("alert")).textContent).toContain("Tải bản mới bị ngắt.");
  await user.click(screen.getByRole("button", { name: "Cập nhật" }));
  expect(calls("install_update")).toHaveLength(2);
  expect(screen.queryByRole("alert")).toBeNull();
});

test("đang có việc chạy thì Rust từ chối, nút còn nguyên", async () => {
  const { user } = await openApp("#/settings/update", { check_update: found, install_update: fails("Torii đang tạo phụ đề.") });
  await user.click(await screen.findByRole("button", { name: "Cập nhật" }));
  expect((await screen.findByRole("alert")).textContent).toContain("Torii đang tạo phụ đề.");
  expect(screen.getByRole("button", { name: "Cập nhật" })).toBeTruthy();
});

test("rời thẻ rồi quay lại khi đang tải thì vẫn thấy đang tải", async () => {
  await openApp("#/settings/update", { check_update: { ...found, installing: true } });
  expect(await screen.findByText(/Đang tải bản 0\.12\.0/)).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Cập nhật" })).toBeNull();
});

test("bản portable không tự cài được nên mở trang tải", async () => {
  const { user, calls } = await openApp("#/settings/update", { check_update: { ...found, canInstall: false } });
  await user.click(await screen.findByRole("button", { name: "Mở trang tải" }));
  expect(calls("open_release")).toHaveLength(1);
  expect(screen.queryByRole("button", { name: "Cập nhật" })).toBeNull();
});

test("không có mạng thì báo và kiểm tra lại được", async () => {
  let online = false;
  const { user } = await openApp("#/settings/update", {
    check_update: () => {
      if (!online) throw "Không kiểm tra được bản mới.";
      return { ...found, newest: null };
    },
  });
  expect((await screen.findByRole("alert")).textContent).toContain("Không kiểm tra được bản mới.");
  online = true;
  await user.click(screen.getByRole("button", { name: "Thử lại" }));
  await waitFor(() => expect(screen.getByText("Bạn đang dùng bản mới nhất")).toBeTruthy());
});
