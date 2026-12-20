# Protocol and engine notes

Findings from reverse engineering the BlackShark V2 Pro (2020, `1532:0528`), verified on
hardware. Written so the next person (or the Linux port) does not have to rediscover them.

## 1. Headset control channel (USB HID)

- Interface 3, usage page `0xFF00`, usage `1`. Feature reports, 64 bytes, report ID `0xFF`.
- Request frame: `FF 0A 00 | kind 04 module F1 | len reg data...`
  - `kind`: `FD` = read, `FF` = write.
  - `len` counts itself, `reg` and `data`.
- Reply: `FF <n> 05 | FE 12 04 1F | len reg data...`. The reply is fresh when `n != 01`;
  otherwise the dongle is repeating the idle frame `FF 01 00 ...`, so poll again.
- Writes are not acknowledged. Verify by reading back where a register supports it.

| Function | Module | Register | Notes |
| --- | --- | --- | --- |
| Battery | `0x12` | `0x05` | reply byte 11 = state (`01`-`03` discharging, `06` full, `09` charging), bytes 12-13 = millivolts big-endian, byte 14 = percent (unreliable while charging) |
| Auto power-off | `0x12` | `0x41` | write body `[0x41, enabled, secs_lo, secs_hi]`; 15-60 minutes; readable |
| Sidetone | `0x0E` | n/a | write body `[01 04 00 X]`, `X = 192 + round(level * 46 / 100)`; no read-back exists, so the bridge remembers the last value |

## 2. THX engine (spatial audio, EQ, mic effects)

The THX processing runs in Windows audio processing objects (APOs) that are already
installed system-wide by the THX driver packages. Settings are applied by a small control
library that Synapse ships (`ThxV3Native_*.dll`, Razer-signed). It can be driven from any
process; Synapse does not need to be running. Settings persist across processes.

Calling rules, all learned the hard way:

1. **cdecl**, first argument is the headset *container id* string, found with
   `GetAudioDeviceListBySystem`. Call `DeviceInitialize(id)` first and wait ~0.7 s.
2. **COM must be initialised on the calling thread** (`CoInitializeEx`, multithreaded),
   otherwise the device list comes back as `{"result":false}`.
3. **Booleans are passed as a full 32-bit 0 or 1.** Passing a lone byte works in a debug
   build but let the optimised build turn `false` into `true`: the upper register bits are
   undefined on x64 and the library reads the whole register.
4. **Setters return `true` even when ignored.** Always verify by reading the value back.
5. **Never pass a name the engine did not list** (presets, rooms, mic presets): it throws a
   C++ exception (`0xE06D7363`) that terminates the host process. Validate against
   `Get*List` first.
6. **EQ setters take a bare JSON array** (`[4,4,4,3,-2,-7,-4,-2,-3,-5]`), while the getters
   reply with an object (`{"eq":[...],"result":true}`). Sending the object back crashes as in
   rule 5.
7. Strings returned by the library must be freed with the library's own `FreeMalloc`.
8. The `GetRenderRoom` value `Game Default` is not in the room list (it comes from the
   preset file), so rooms are not exposed as a control. Never pass `Game Default` back.
9. Selecting a mic preset replaces the mic EQ gains with that preset's defaults. Set the
   preset first, then the gains. Applying a profile does both presets before anything else and
   reads each setting just before its turn, so whatever a preset moved is put back. The sound
   EQ behaves differently: the engine keeps one curve per preset and per Spatial Audio state,
   and writing it replaces that curve for good. A hardware test that writes it must read and
   restore the same preset and state.
10. **A blank room is dangerous.** If `GetRenderRoom` returns `""`, switching spatial audio on
    makes the library write unset memory (room sizes around 1e29) into the audio driver's
    configuration, and the live effect can stop following changes until Windows Audio is
    restarted. Canal checks the room when it attaches and, if it is blank, sets `DryStudio`
    (a listed room) before anything else. The configuration is the JSON value
    `{d5e8f0ab-4de6-4d91-ab21-68868dda6a4a},6` under the endpoint's `Properties` key in
    `HKLM\...\MMDevices\Audio\Render\{id}`; its `sequenceNumber` goes up with every commit.
    It is a quick way to see whether a call reached the driver, and what room it carries.
11. **A read-back is not proof of sound.** The library reports its own stored value. Check
    audio changes by ear, or by comparing that configuration before and after.

Value formats: render volume `0-100`; mic volume uses `GetCaptureVolumeBySystem` (`0-100`;
the plain `GetCaptureVolume` is on a different scale); voice gate level is a float in dB.

## 3. Verification record

All 27 controls were changed and restored through the HTTP API on hardware, compared against
a snapshot taken beforehand. That checks the library's stored values only (see rule 11).

By ear: sidetone, THX Spatial Audio (through the library directly), and, through Canal, a
run of spatial, Bass Boost and Sound Normalization changes that audibly altered the music.
The three were not told apart. During testing Synapse was also used as a control: its
spatial toggle writes the same driver configuration Canal does.
