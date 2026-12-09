import io, re, sys

sys.stdout.reconfigure(encoding='utf-8', errors='replace')

path = r'E:\AI-Security\QVM-Lite\.resize-gate\ResizeAcceptance\bin\Debug\net10.0\resize_acceptance.log'
lines = io.open(path, encoding='utf-8').read().split('\n')

sections = {}
cur = None
for l in lines:
    m = re.match(r'^===== (.+?) \(actual window (\d+)x(\d+)\) =====$', l)
    if m:
        cur = m.group(1)
        sections[cur] = {'w': int(m.group(2)), 'h': int(m.group(3)), 'rows': []}
    elif cur and l.startswith('alive:'):
        cur = None
    elif cur is not None:
        sections[cur]['rows'].append(l)

problems = []
for name, s in sections.items():
    w, h = s['w'], s['h']
    rows = s['rows'][:h]
    if len(rows) < h:
        problems.append(f'{name}: only {len(rows)} rows captured for height {h}')
    for i, r in enumerate(rows):
        if len(r) > w:
            problems.append(f'{name} row {i}: {len(r)} chars > width {w}: {r[:60]!r}')
    # Non-ASCII outside the allowed single-width set.
    for i, r in enumerate(rows):
        for ch in r:
            cp = ord(ch)
            if 0x20 <= cp <= 0x7E or ch in set('\u2502\u2500\u250c\u2510\u2514\u2518\u251c\u2524\u2588\u00b2\u27e9'):
                continue
            problems.append(f'{name} row {i}: unexpected glyph U+{cp:04X} {ch!r}')
            break

print(f'sections analysed: {len(sections)}')
for name, s in sections.items():
    panel_titles = [t for t in ('Assembly', 'Quantum State', 'Measurement',
                                'Execution Trace', 'Help', 'QVM-Lite (compact)')
                    if any(t in r for r in s['rows'])]
    print(f'  {name:28s} {s["w"]:>3}x{s["h"]:<3}  panels: {", ".join(panel_titles) or "-"}')

print()
if problems:
    print(f'PROBLEMS ({len(problems)}):')
    for p in problems[:20]:
        print(' -', p)
    sys.exit(1)
print('PASS: no residue, no overflow, only single-width glyphs in every frame')
