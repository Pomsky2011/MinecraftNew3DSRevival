#!/usr/bin/env python3
"""Summarises assets/<release>/vectors/placement.txt (the game's own placement of every block item,
`./gradlew placementVectors`): which items place one state whatever the context, which place another
block than their own (a wall torch), which can't be placed, and how the placed state varies by block
property. Needs mod/build/block-states/blocks.txt (`./gradlew blockStates`). Run:
python3 tools/analyze_placement.py [item ...]   (an item's rows are printed)"""
import collections, sys

ROOT = 'assets/1.21.11'
blocks = {}   # name -> dict(count, default, props[(name, values)])
decode = {}   # java id -> (block, tuple of value indices)
cur = None
for line in open('mod/build/block-states/blocks.txt'):
    w = line.split()
    if not w: continue
    if w[0] == 'block':
        cur = w[1]; blocks[cur] = {'count': int(w[2]), 'default': int(w[3]), 'props': []}
    elif w[0] == 'prop':
        blocks[cur]['props'].append((w[1], w[2:]))
    elif w[0] == 'state':
        bar = w.index('|')
        decode[int(w[1])] = (cur, tuple(int(x) for x in w[2:bar]))

data = {}
cur = None
for line in open(f'{ROOT}/vectors/placement.txt'):
    w = line.split()
    if w[0] == 'item':
        cur = w[1]; data[cur] = []
    elif w[0] == 'face':
        data[cur].append(((int(w[1]), int(w[3])), [(t.rsplit('*', 1)[0], int(t.rsplit('*', 1)[1])) for t in w[4:]]))

def values(name):
    c = collections.Counter()
    for _, row in data[name]:
        for v, n in row: c[v] += n
    return c

const, varying, never, other_block, throws = [], [], [], [], []
for name in data:
    c = values(name)
    if 'E' in c: throws.append(name)
    real = {v for v in c if v not in '-E'}
    if not real: never.append(name); continue
    results = {decode[int(v)][0] for v in real}
    if results != {name}: other_block.append((name, sorted(results)))
    if len(c) == 1: const.append(name)
    else: varying.append(name)
print(f'{len(data)} block items: {len(const)} always place one state, {len(varying)} vary, {len(never)} never place, {len(throws)} throw')
print('never place:', never)
print(f'{len(other_block)} place another block than their own:')
for n, r in other_block: print('   ', n, '->', ', '.join(x.split(':')[1] for x in r))

def props_varying(name):
    vals = collections.defaultdict(set); blk = None
    for _, row in data[name]:
        for v, n in row:
            if v in '-E': continue
            blk, idx = decode[int(v)]
            for i, x in enumerate(idx): vals[(blk, i)].add(x)
    return [(blocks[b]['props'][i][0], len(s)) for (b, i), s in vals.items() if len(s) > 1]

count = collections.Counter(); examples = {}
for name in varying:
    for p, n in props_varying(name):
        count[p] += 1; examples.setdefault(p, []).append(name.split(':')[1])
print('\nproperties that vary with the context, and how many items:')
for p, n in count.most_common():
    print(f'  {p:18} {n:4}  e.g. {", ".join(examples[p][:4])}')
only_null = [n for n in varying if not props_varying(n)]
print('\nvary only by whether they can be placed (no property varies):', len(only_null))
print('  ', [n.split(':')[1] for n in only_null])
for a in sys.argv[1:]:
    print('==', a)
    for k, row in data[a]:
        print(k, ' '.join(f'{v}*{n}' for v, n in row)[:220])
