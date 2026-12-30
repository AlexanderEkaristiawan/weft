import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import {
  disableAppLock,
  isAppLockEnabled,
  readAppLockConfig,
  setAppLockPin,
  setAutoLockMinutes,
  verifyAppLockPin,
} from "../appLock";
import { AppLockScreen } from "../components/AppLockScreen";

describe("appLock", () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  it("stores a salted hash, verifies the PIN, updates timeout, and disables cleanly", async () => {
    expect(isAppLockEnabled()).toBe(false);

    await setAppLockPin("1234", 5);
    expect(isAppLockEnabled()).toBe(true);

    const cfg = readAppLockConfig();
    expect(cfg).not.toBeNull();
    expect(cfg?.hash).not.toBe("1234");
    expect(cfg?.autoLockMinutes).toBe(5);

    expect(await verifyAppLockPin("1234")).toBe(true);
    expect(await verifyAppLockPin("9999")).toBe(false);

    setAutoLockMinutes(15);
    expect(readAppLockConfig()?.autoLockMinutes).toBe(15);

    disableAppLock();
    expect(isAppLockEnabled()).toBe(false);
  });

  it("AppLockScreen rejects wrong PIN and unlocks on correct PIN", async () => {
    await setAppLockPin("4321", 5);
    const onUnlock = vi.fn();
    render(<AppLockScreen onUnlock={onUnlock} />);

    const input = screen.getByLabelText("PIN");
    fireEvent.change(input, { target: { value: "0000" } });
    fireEvent.click(screen.getByRole("button", { name: "Unlock" }));

    expect((await screen.findByRole("alert")).textContent).toContain("Incorrect PIN");
    expect(onUnlock).not.toHaveBeenCalled();

    fireEvent.change(input, { target: { value: "4321" } });
    fireEvent.click(screen.getByRole("button", { name: "Unlock" }));

    await waitFor(() => expect(onUnlock).toHaveBeenCalledTimes(1));
  });
});
