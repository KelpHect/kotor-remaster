// Exports what tools/analysis/k2_match.py compares: one JSON line for each function with its
// calls, data references, constants and field offsets in address order, the decompiler's BSim
// features, and (second file) the decompiled C in the format of re_lookup.py.
// Usage (headless, on a copy of the analysed project):
//   analyzeHeadless <folder> <project> -process swkotor2.exe -noanalysis -readOnly
//     -scriptPath tools/ghidra -postScript ExportForMatching.java <features.jsonl> <pseudocode.jsonl> [threads]
// @category KotOR

import java.io.BufferedWriter;
import java.io.PrintWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.List;
import java.util.TreeMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.atomic.AtomicInteger;

import ghidra.app.decompiler.DecompInterface;
import ghidra.app.decompiler.DecompileResults;
import ghidra.app.decompiler.signature.SignatureResult;
import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.address.AddressRange;
import ghidra.program.model.address.AddressSetView;
import ghidra.program.model.lang.Register;
import ghidra.program.model.listing.Function;
import ghidra.program.model.listing.Instruction;
import ghidra.program.model.mem.MemoryBlock;
import ghidra.program.model.scalar.Scalar;
import ghidra.program.model.symbol.RefType;

public class ExportForMatching extends GhidraScript {

    /** BSim's "medium_32" signature settings. */
    private static final int SIGNATURE_SETTINGS = 0x49;
    private static final int TIMEOUT_SECONDS = 120;

    private final List<DecompInterface> decompilers = new ArrayList<>();
    private final ThreadLocal<DecompInterface> decompiler = ThreadLocal.withInitial(() -> {
        DecompInterface created = new DecompInterface();
        created.toggleCCode(true);
        created.toggleSyntaxTree(false);
        created.setSimplificationStyle("decompile");
        created.setSignatureSettings(SIGNATURE_SETTINGS);
        created.openProgram(currentProgram);
        synchronized (decompilers) {
            decompilers.add(created);
        }
        return created;
    });

    private static String esc(String text) {
        StringBuilder b = new StringBuilder(text.length() + 16);
        for (int i = 0; i < text.length(); i++) {
            char c = text.charAt(i);
            switch (c) {
                case '"': b.append("\\\""); break;
                case '\\': b.append("\\\\"); break;
                case '\n': b.append("\\n"); break;
                case '\r': break;
                case '\t': b.append("\\t"); break;
                default:
                    if (c < 0x20 || c > 0x7e) {
                        b.append(String.format("\\u%04x", (int) c));
                    } else {
                        b.append(c);
                    }
            }
        }
        return b.toString();
    }

    private boolean inCode(long value) {
        MemoryBlock block = currentProgram.getMemory().getBlock(toAddr(value));
        return block != null && block.isExecute();
    }

    private boolean inData(long value) {
        MemoryBlock block = currentProgram.getMemory().getBlock(toAddr(value));
        return block != null && !block.isExecute() && !block.getName().equals("Headers");
    }

    private void address(StringBuilder refs, long value, Instruction ins, int operand, boolean memory) {
        String shown = ins.getDefaultOperandRepresentation(operand).toLowerCase();
        String mnemonic = ins.getMnemonicString();
        int floating = 0;
        if (memory && (mnemonic.startsWith("F") || mnemonic.endsWith("SS") || mnemonic.endsWith("SD"))) {
            floating = shown.contains("double") || shown.contains("qword") || mnemonic.endsWith("SD") ? 8 : 4;
        }
        RefType kind = ins.getOperandRefType(operand);
        String use = !memory || mnemonic.equals("LEA") ? "o" : kind != null && kind.isWrite() ? "w" : "r";
        refs.append(",[\"d\",").append(value).append(",\"").append(use).append("\",").append(floating).append("]");
    }

    private void operands(StringBuilder refs, Instruction ins, AddressSetView body) {
        boolean call = ins.getFlowType().isCall();
        boolean jump = ins.getFlowType().isJump();
        if (call || jump) {
            Address[] flows = ins.getFlows();
            boolean direct = false;
            for (Address to : flows) {
                if (to.isMemoryAddress() && ins.getDefaultOperandRepresentation(0).startsWith("0x")) {
                    direct = true;
                    if (call) {
                        refs.append(",[\"c\",").append(to.getOffset()).append("]");
                    } else if (!body.contains(to)) {
                        refs.append(",[\"j\",").append(to.getOffset()).append("]");
                    }
                }
            }
            if (direct) {
                return;
            }
        }
        for (int i = 0; i < ins.getNumOperands(); i++) {
            String shown = ins.getDefaultOperandRepresentation(i);
            boolean memory = shown.indexOf('[') >= 0;
            Object[] parts = ins.getOpObjects(i);
            if (!memory) {
                if (parts.length == 1 && parts[0] instanceof Register && call) {
                    refs.append(",[\"r\"]");
                }
                for (Object part : parts) {
                    long value;
                    if (part instanceof Scalar) {
                        value = ((Scalar) part).getUnsignedValue();
                    } else if (part instanceof Address) {
                        value = ((Address) part).getOffset();
                    } else {
                        continue;
                    }
                    if (inData(value)) {
                        address(refs, value, ins, i, false);
                    } else if (inCode(value)) {
                        if (!jump && currentProgram.getFunctionManager().getFunctionAt(toAddr(value)) != null) {
                            refs.append(",[\"p\",").append(value).append("]");
                        }
                    } else {
                        refs.append(",[\"k\",").append(value).append("]");
                    }
                }
                continue;
            }
            boolean based = false;
            boolean frame = false;
            long displacement = 0;
            boolean absolute = false;
            for (Object part : parts) {
                if (part instanceof Register) {
                    String name = ((Register) part).getName();
                    if (name.equals("FS_OFFSET") || name.equals("FS")) {
                        frame = true;
                    }
                    based = true;
                    frame |= name.equals("ESP") || name.equals("EBP");
                } else {
                    long value = part instanceof Scalar ? ((Scalar) part).getUnsignedValue()
                            : part instanceof Address ? ((Address) part).getOffset() : 0;
                    if (inData(value)) {
                        address(refs, value, ins, i, true);
                        absolute = true;
                    } else if (part instanceof Scalar && (value > 8 || value == 4 && !shown.contains("*"))) {
                        displacement = value;
                    }
                }
            }
            if (absolute) {
                continue;
            }
            if (call) {
                refs.append(",[\"v\",").append(displacement).append("]");
            } else if (based && !frame && !jump) {
                refs.append(",[\"m\",").append(displacement).append("]");
            }
        }
    }

    private String[] describe(Function function) {
        AddressSetView body = function.getBody();
        long entry = function.getEntryPoint().getOffset();
        StringBuilder refs = new StringBuilder();
        TreeMap<String, Integer> mnemonics = new TreeMap<>();
        int instructions = 0;
        for (Instruction ins : currentProgram.getListing().getInstructions(body, true)) {
            instructions++;
            mnemonics.merge(ins.getMnemonicString(), 1, Integer::sum);
            operands(refs, ins, body);
        }
        StringBuilder ranges = new StringBuilder();
        for (AddressRange range : body) {
            ranges.append(ranges.length() == 0 ? "[" : ",[").append(range.getMinAddress().getOffset()).append(",")
                    .append(range.getMaxAddress().getOffset() + 1).append("]");
        }
        StringBuilder counts = new StringBuilder();
        mnemonics.forEach((name, count) -> counts.append(counts.length() == 0 ? "\"" : ",\"").append(name)
                .append("\":").append(count));
        String c = null;
        String error = "";
        StringBuilder features = new StringBuilder();
        if (!function.isThunk()) {
            DecompInterface decomp = decompiler.get();
            DecompileResults result = decomp.decompileFunction(function, TIMEOUT_SECONDS, monitor);
            if (result != null && result.getDecompiledFunction() != null) {
                c = result.getDecompiledFunction().getC();
            } else {
                error = result == null ? "no result" : result.getErrorMessage();
            }
            SignatureResult signature = decomp.generateSignatures(function, false, TIMEOUT_SECONDS, monitor);
            if (signature != null && signature.features != null) {
                for (int feature : signature.features) {
                    features.append(features.length() == 0 ? "" : ",").append(feature);
                }
            }
        }
        String target = "";
        if (function.isThunk() && function.getThunkedFunction(true) != null) {
            Function thunked = function.getThunkedFunction(true);
            target = ",\"thunk\":\"" + esc(thunked.isExternal() ? thunked.getName(true)
                    : thunked.getEntryPoint().toString()) + "\"";
        }
        String row = "{\"ea\":" + entry + ",\"name\":\"" + esc(function.getName(true)) + "\",\"size\":"
                + body.getNumAddresses() + ",\"n\":" + instructions + target + ",\"ranges\":[" + ranges + "],\"mn\":{"
                + counts + "},\"refs\":[" + (refs.length() == 0 ? "" : refs.substring(1)) + "],\"sig\":[" + features
                + "]}";
        String text = "{\"entry\":\"" + function.getEntryPoint() + "\",\"name\":\"" + esc(function.getName(true))
                + "\",\"size\":" + body.getNumAddresses() + ",\"instructions\":" + instructions + ",\"thunk\":"
                + function.isThunk() + ",\"signature\":\"" + esc(function.getPrototypeString(true, true)) + "\","
                + (c != null ? "\"pseudocode\":\"" + esc(c) + "\"}" : "\"pseudocode_error\":\"" + esc(error) + "\"}");
        return new String[] {row, text};
    }

    @Override
    public void run() throws Exception {
        String[] args = getScriptArgs();
        if (args.length < 2) {
            printerr("usage: ExportForMatching.java <features.jsonl> <pseudocode.jsonl> [threads]");
            return;
        }
        int threads = args.length > 2 ? Integer.parseInt(args[2]) : 4;
        List<Function> functions = new ArrayList<>();
        for (Function function : currentProgram.getFunctionManager().getFunctions(true)) {
            functions.add(function);
        }
        ExecutorService pool = Executors.newFixedThreadPool(threads);
        AtomicInteger done = new AtomicInteger();
        List<Future<String[]>> rows = new ArrayList<>();
        long start = System.currentTimeMillis();
        for (Function function : functions) {
            rows.add(pool.submit(() -> {
                String[] row = describe(function);
                int count = done.incrementAndGet();
                if (count % 2000 == 0) {
                    println(count + " functions, " + (System.currentTimeMillis() - start) / 1000 + " s");
                }
                return row;
            }));
        }
        int failed = 0;
        try (PrintWriter features = new PrintWriter(writer(args[0])); PrintWriter code = new PrintWriter(writer(args[1]))) {
            for (int i = 0; i < rows.size(); i++) {
                try {
                    String[] row = rows.get(i).get();
                    features.print(row[0] + "\n");
                    code.print(row[1] + "\n");
                } catch (Exception failure) {
                    failed++;
                    printerr(functions.get(i) + ": " + failure);
                }
            }
        } finally {
            pool.shutdownNow();
            for (DecompInterface created : decompilers) {
                created.dispose();
            }
        }
        println("functions=" + functions.size() + " failed=" + failed + " seconds="
                + (System.currentTimeMillis() - start) / 1000);
    }

    private static BufferedWriter writer(String path) throws Exception {
        return Files.newBufferedWriter(Paths.get(path), StandardCharsets.UTF_8);
    }
}
