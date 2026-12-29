// The whole fix. The remote's HID report map has one Input item (report 0xF0, Amazon's own
// data) that declares no usage, and Windows' parser rejects the entire map because of it.
// Marking that field "constant" (81 00 -> 81 01) makes the map valid. Length is unchanged.
#pragma once
#include <string.h>
static const unsigned char kBad[] = {
    0x06,0xFF,0x00, 0x09,0x00, 0xA1,0x01,            // vendor collection
    0x85,0xF0, 0x95,0x50, 0x75,0x08, 0x15,0x00, 0x25,0xFF,
    0x81,0x00,                                       // Input with no usage
    0x85,0xF1 };
#define FIX_OFFSET 18                                // index of the 00 after 81

// Returns 1 only if the exact faulty sequence occurs exactly once; otherwise changes nothing.
static int FixReportMap(unsigned char *map, size_t len)
{
    size_t i, at = 0; int hits = 0;
    if (!map || len < sizeof(kBad)) return 0;
    for (i = 0; i + sizeof(kBad) <= len; i++)
        if (!memcmp(map + i, kBad, sizeof(kBad))) { at = i; hits++; }
    if (hits != 1) return 0;
    map[at + FIX_OFFSET] = 0x01;
    return 1;
}

// Button routing. Every button report is rewritten into the remote's own vendor report 0xEF,
// which Windows itself ignores, so only the mapper app reacts to it:
//   keyboard 01 kk kk kk  -> EF 01 kk 00      media 02 lo hi ..  -> EF 02 lo hi
//   release (all zero)    -> EF 00 00 00      app buttons (EF A1..A4) are left as they are
// Returns the new report length; anything unexpected is returned unchanged.
static size_t RouteReport(unsigned char *r, size_t len, size_t cap)
{
    unsigned char a = 0, b = 0, c = 0; size_t i;
    if (!r || cap < 4) return len;
    if (r[0] == 0x01 && len >= 4) {
        for (i = 1; i < 4 && !b; i++) b = r[i];
        if (b) a = 0x01;
    } else if (r[0] == 0x02 && len >= 5) {
        for (i = 1; i < 5 && !(b | c); i += 2) { b = r[i]; c = r[i + 1]; }
        if (b | c) a = 0x02;
    } else return len;
    r[0] = 0xEF; r[1] = a; r[2] = b; r[3] = c;
    return 4;
}
