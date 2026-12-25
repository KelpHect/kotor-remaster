// Names the functions of the current program from a table and notes where each name comes from.
// The table is tab separated with a header: address, name, confidence, how_matched, k1_address
// (tools/analysis/k2_match.py writes it). Class::Method becomes a function in a class namespace. A name
// of low confidence ends in _unsure. Every function gets a header comment with its KOTOR 1 twin.
// Usage (headless, on a copy of the project, which it changes):
//   analyzeHeadless <folder> <project> -process swkotor2.exe -noanalysis
//     -scriptPath tools/ghidra -postScript ApplyNames.java <k2_names.tsv>
// @category KotOR

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.stream.Collectors;

import ghidra.app.script.GhidraScript;
import ghidra.app.util.NamespaceUtils;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.Function;
import ghidra.program.model.symbol.Namespace;
import ghidra.program.model.symbol.SourceType;
import ghidra.program.model.symbol.SymbolType;
import ghidra.util.exception.DuplicateNameException;

public class ApplyNames extends GhidraScript {

    private final Map<String, Namespace> spaces = new HashMap<>();

    private Namespace space(String path) throws Exception {
        Namespace known = spaces.get(path);
        if (known == null) {
            known = NamespaceUtils.createNamespaceHierarchy(path, null, currentProgram, SourceType.IMPORTED);
            if (known.getSymbol().getSymbolType() == SymbolType.NAMESPACE) {
                known = currentProgram.getSymbolTable().convertNamespaceToClass(known);
            }
            spaces.put(path, known);
        }
        return known;
    }

    /** The parts of a qualified name in characters that Ghidra takes. */
    private static String clean(String name) {
        return Arrays.stream(name.split("::")).map(part -> part.replaceAll("[^A-Za-z0-9_~<>,@$?]", "_"))
                .collect(Collectors.joining("::"));
    }

    @Override
    public void run() throws Exception {
        List<String> lines = Files.readAllLines(Paths.get(getScriptArgs()[0]), StandardCharsets.UTF_8);
        Map<String, Integer> used = new HashMap<>();
        int named = 0;
        int missing = 0;
        for (String line : lines.subList(1, lines.size())) {
            String[] cells = line.split("\t", -1);
            Address address = toAddr(Long.decode(cells[0]));
            Function function = currentProgram.getFunctionManager().getFunctionAt(address);
            if (function == null) {
                missing++;
                continue;
            }
            int split = cells[1].lastIndexOf("::");
            Namespace owner = split > 0 ? space(clean(cells[1].substring(0, split))) : currentProgram.getGlobalNamespace();
            String name = clean(cells[1].substring(split > 0 ? split + 2 : 0)) + (cells[2].equals("low") ? "_unsure" : "");
            int count = used.merge(owner.getName(true) + "::" + name, 1, Integer::sum);
            try {
                function.getSymbol().setNameAndNamespace(count > 1 ? name + "_" + count : name, owner, SourceType.IMPORTED);
            } catch (DuplicateNameException another) {
                // a label with this name is there already
            }
            function.setComment((cells[4].isEmpty() ? "No KOTOR 1 twin known." : "KOTOR 1 twin: " + cells[4] + ".") + " "
                    + cells[2] + " (" + cells[3] + ")");
            named++;
        }
        println("named=" + named + " missing=" + missing);
    }
}
