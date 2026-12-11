import assert from "node:assert/strict";
import test from "node:test";
import {assertLocalQaMemory, localQaTempRoot} from "./runtime-qa-memory.mjs";

test("local Linux QA places snapshots and browser temporaries on disk", () => {
    const filesystem = (candidate) => ({type: candidate === "/ram" ? 0x01021994 : 0xef53});
    const fixture = {platform: "linux", statfs: filesystem, access() {}};
    assert.equal(localQaTempRoot({...fixture, preferred: "/ram"}), "/var/tmp");
    assert.equal(localQaTempRoot({...fixture, preferred: "/qa-disk"}), "/qa-disk");
    assert.throws(() => localQaTempRoot({
        ...fixture, preferred: "/ram", access() { throw new Error("not writable"); },
    }), /disk-backed temporary directory/);
});

test("local preflight rejects insufficient host memory and preserves CI or unreported hosts", () => {
    const low = () => "MemTotal: 32000000 kB\nMemAvailable: 2097152 kB\n";
    const fixture = {platform: "linux", ci: "", read: low, availableInContainer: () => undefined};
    assert.throws(() => assertLocalQaMemory(3, fixture), /Linux reports 2\.0 GiB/);
    assert.doesNotThrow(() => assertLocalQaMemory(1.5, fixture));
    assert.doesNotThrow(() => assertLocalQaMemory(3, {...fixture, ci: "true"}));
    assert.doesNotThrow(() => assertLocalQaMemory(3, {...fixture, platform: "darwin"}));
    assert.doesNotThrow(() => assertLocalQaMemory(3, {...fixture, read: () => ""}));
});

test("local preflight respects a lower available cgroup limit and permits the exact boundary", () => {
    const fixture = {
        platform: "linux",
        ci: "",
        read: () => "MemAvailable: 6291456 kB\n",
        availableInContainer: () => 2 * 1024 ** 3,
    };
    assert.throws(() => assertLocalQaMemory(3, fixture), /The container allows 2\.0 GiB/);
    assert.doesNotThrow(() => assertLocalQaMemory(2, fixture));
    assert.throws(() => assertLocalQaMemory(2, {
        ...fixture,
        read: () => "MemAvailable: 1048576 kB\n",
    }), /Linux reports 1\.0 GiB/);
    assert.doesNotThrow(() => assertLocalQaMemory(3, {
        ...fixture,
        ci: "true",
        availableInContainer: () => { throw new Error("CI must not read the cgroup"); },
    }));
});

test("local preflight catches exhausted cgroup memory without a proc memory view", () => {
    assert.throws(() => assertLocalQaMemory(1, {
        platform: "linux",
        ci: "",
        read: () => { throw new Error("proc unavailable"); },
        availableInContainer: () => 0,
    }), /The container allows 0\.0 GiB/);
});
