"""Independent reference validation of QVM-Lite against Qiskit.

Offline development tool — NOT a project dependency, not part of the build.

Compares QVM-Lite's exact state-vector probabilities against Qiskit's
``Statevector`` for a set of circuits, plus the sampled Bell/GHZ/superposition
distributions from the shipped examples.

Run from the repository root:
    python docs/reference/qiskit_check.py
"""

import json
import subprocess
import sys
from pathlib import Path

from qiskit import QuantumCircuit
from qiskit.quantum_info import Statevector

ROOT = Path(__file__).resolve().parents[2]
QVM = ROOT / "target" / "release" / "qvm.exe"
if not QVM.exists():
    QVM = ROOT / "target" / "release" / "qvm"

EPS = 5e-7  # QVM-Lite prints |a|² with 6 decimal places
results = []


def record(name, ok, detail=""):
    print(f"  [{'PASS' if ok else 'FAIL'}] {name} {detail}")
    results.append(ok)


def qvm_run(program_path, shots=1, seed=1, state=True):
    args = [str(QVM), "run", str(program_path), "--shots", str(shots), "--seed", str(seed)]
    if state:
        args.append("--state")
    return subprocess.run(
        args,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=True,
    ).stdout


def qvm_probs(state_text):
    """Parse `|010⟩  ... |a|² = 0.25` lines into {qiskit_key: probability}."""
    probs = {}
    for line in state_text.splitlines():
        line = line.strip()
        if not line.startswith("|") or "|a|² =" not in line:
            continue
        bits = line[1 : line.index("⟩")]
        prob = float(line.split("|a|² = ")[1])
        # QVM-Lite prints the basis label MSB-first (q_{n-1} ... q0), which is
        # the same textual convention Qiskit uses for its probability keys.
        probs[bits] = prob
    return probs


def compare_circuit(label, qc, source_lines):
    """Compare QVM-Lite's exact distribution with Qiskit's for one circuit."""
    ref = Statevector(qc).probabilities_dict()
    tmp = ROOT / "target" / "gate_check.qvma"
    tmp.write_text("\n".join(source_lines) + "\nHALT\n", encoding="utf-8")
    got = qvm_probs(qvm_run(tmp))
    keys = set(ref) | set(got)
    ok = True
    for key in sorted(keys):
        a = got.get(key, 0.0)
        b = ref.get(key, 0.0)
        if abs(a - b) > EPS:
            ok = False
            print(f"      mismatch |{key}>: qvm={a:.12f} qiskit={b:.12f}")
    record(label, ok, f"({len(keys)} basis states)")


# A generic input preparation that both QVM-Lite and Qiskit can build with
# gates that exist in the ISA: H, T, SX on each qubit gives a state with
# non-trivial amplitudes and phases.
GENERIC = ["H q0", "T q0", "SX q0", "H q1", "T q1", "SX q1"]
qiskit_generic = lambda: (
    lambda qc: [
        (qc.h(0), qc.t(0), qc.sx(0), qc.h(1), qc.t(1), qc.sx(1)),
    ][0] and qc
)(QuantumCircuit(2))

# ================================================================ Bell (exact)
bell = QuantumCircuit(2)
bell.h(0)
bell.cx(0, 1)
compare_circuit(
    "Bell state (H q0, CNOT q0,q1)",
    bell,
    ["QALLOC q0", "QALLOC q1", "H q0", "CNOT q0, q1"],
)

# ================================================================ GHZ (exact)
ghz = QuantumCircuit(3)
ghz.h(0)
ghz.cx(0, 1)
ghz.cx(1, 2)
compare_circuit(
    "GHZ state (3 qubits)",
    ghz,
    ["QALLOC q0", "QALLOC q1", "QALLOC q2", "H q0", "CNOT q0, q1", "CNOT q1, q2"],
)

# ================================================ every single-qubit gate
single = [
    ("H", lambda qc: qc.h(0)),
    ("X", lambda qc: qc.x(0)),
    ("Y", lambda qc: qc.y(0)),
    ("Z", lambda qc: qc.z(0)),
    ("S", lambda qc: qc.s(0)),
    ("SDG", lambda qc: qc.sdg(0)),
    ("T", lambda qc: qc.t(0)),
    ("TDG", lambda qc: qc.tdg(0)),
    ("SX", lambda qc: qc.sx(0)),
    ("SXDG", lambda qc: qc.sxdg(0)),
    ("I", lambda qc: qc.id(0)),
]
for name, fn in single:
    qc = QuantumCircuit(2)
    qc.h(0)
    qc.t(0)
    qc.sx(0)
    qc.h(1)
    qc.t(1)
    qc.sx(1)
    fn(qc)
    compare_circuit(
        f"Gate {name}",
        qc,
        ["QALLOC q0", "QALLOC q1", *GENERIC, f"{name} q0"],
    )

# ================================================ every two-qubit gate
two = [
    ("CNOT", lambda qc: qc.cx(1, 0), "CNOT q1, q0"),
    ("CZ", lambda qc: qc.cz(1, 0), "CZ q1, q0"),
    ("SWAP", lambda qc: qc.swap(1, 0), "SWAP q1, q0"),
    ("CH", lambda qc: qc.ch(1, 0), "CH q1, q0"),
]
for name, fn, line in two:
    qc = QuantumCircuit(2)
    qc.h(0)
    qc.t(0)
    qc.sx(0)
    qc.h(1)
    qc.t(1)
    qc.sx(1)
    fn(qc)
    compare_circuit(
        f"Gate {name}",
        qc,
        ["QALLOC q0", "QALLOC q1", *GENERIC, line],
    )

# ================================================ three-qubit gates
three_two = []
qc = QuantumCircuit(3)
qc.h(0)
qc.t(1)
qc.sx(2)
qc.ccx(0, 1, 2)
compare_circuit(
    "Gate CCX (Toffoli)",
    qc,
    ["QALLOC q0", "QALLOC q1", "QALLOC q2", "H q0", "T q1", "SX q2", "CCX q0, q1, q2"],
)

qc = QuantumCircuit(3)
qc.h(0)
qc.t(1)
qc.sx(2)
qc.cswap(0, 1, 2)
compare_circuit(
    "Gate CSWAP (Fredkin)",
    qc,
    ["QALLOC q0", "QALLOC q1", "QALLOC q2", "H q0", "T q1", "SX q2", "CSWAP q0, q1, q2"],
)

# ================================================ sampled distributions
print("\n  Sampled distributions from the shipped examples (10 000 shots):")


def summary_of(example, shots=10000, seed=42):
    out = subprocess.run(
        [str(QVM), "run", str(ROOT / "examples" / f"{example}.qvma"),
         "--shots", str(shots), "--seed", str(seed), "--json"],
        capture_output=True, text=True, encoding="utf-8", errors="replace", check=True,
    ).stdout
    return json.loads(out)


counts = summary_of("bell")["counts"]
record("Bell: only 00/11 occur", set(counts) == {"00", "11"}, str(list(counts)))
record("Bell: P(00) ~ 0.5", abs(counts["00"]["frequency"] - 0.5) < 0.02,
       f"{counts['00']['frequency']:.4f}")
record("Bell: P(11) ~ 0.5", abs(counts["11"]["frequency"] - 0.5) < 0.02,
       f"{counts['11']['frequency']:.4f}")

counts = summary_of("ghz")["counts"]
record("GHZ: only 000/111 occur", set(counts) == {"000", "111"}, str(list(counts)))

counts = summary_of("superposition")["counts"]
record("Superposition: P(0) ~ 0.5", abs(counts["0"]["frequency"] - 0.5) < 0.02,
       f"{counts['0']['frequency']:.4f}")

counts = summary_of("teleportation")["counts"]
record(
    "Teleportation: verification bit r0 = 1 in every outcome",
    all(bits.endswith("1") for bits in counts),
    str(list(counts)),
)

print()
passed = sum(1 for r in results if r)
print(f"{passed}/{len(results)} checks passed")
sys.exit(0 if passed == len(results) else 1)
