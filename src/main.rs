use arbitrary::Arbitrary;
use arbitrary::Unstructured;
use rand::Rng;
use std::collections::HashMap;
use std::fmt;
use std::fmt::Write as _;
use std::fs;
use std::io::Cursor;
use std::io::Write as _;
use vcd::Command;
use vcd::Parser;
use vcd::ScopeItem;
use vcd::Value;

#[derive(Arbitrary, Debug, Clone, Copy, PartialEq)]
enum UdpType {
    Combinational,
    Sequential,
}

#[derive(Arbitrary, Debug, Clone, Copy)]
enum LevelSymbol {
    Zero,
    One,
    X,
    Question,
    B,
}

impl fmt::Display for LevelSymbol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LevelSymbol::Zero => write!(f, "0"),
            LevelSymbol::One => write!(f, "1"),
            LevelSymbol::X => write!(f, "x"),
            LevelSymbol::Question => write!(f, "?"),
            LevelSymbol::B => write!(f, "b"),
        }
    }
}

#[derive(Arbitrary, Debug, Clone, Copy)]
enum EdgeIndicator {
    Star,
    R,
    F,
    P,
    N,
    Explicit(LevelSymbol, LevelSymbol),
}

impl fmt::Display for EdgeIndicator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EdgeIndicator::Star => write!(f, "*"),
            EdgeIndicator::R => write!(f, "r"),
            EdgeIndicator::F => write!(f, "f"),
            EdgeIndicator::P => write!(f, "p"),
            EdgeIndicator::N => write!(f, "n"),
            EdgeIndicator::Explicit(v, w) => write!(f, "({}{})", v, w),
        }
    }
}

#[derive(Arbitrary, Debug, Clone, Copy)]
enum InputSymbol {
    Level(LevelSymbol),
    Edge(EdgeIndicator),
}

impl fmt::Display for InputSymbol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InputSymbol::Level(l) => write!(f, "{}", l),
            InputSymbol::Edge(e) => write!(f, "{}", e),
        }
    }
}

#[derive(Arbitrary, Debug, Clone, Copy)]
enum OutputSymbol {
    Zero,
    One,
    X,
    NoChange,
}

impl fmt::Display for OutputSymbol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OutputSymbol::Zero => write!(f, "0"),
            OutputSymbol::One => write!(f, "1"),
            OutputSymbol::X => write!(f, "x"),
            OutputSymbol::NoChange => write!(f, "-"),
        }
    }
}

#[derive(Arbitrary, Debug, Clone)]
struct TableRow {
    inputs: Vec<InputSymbol>,
    current_state: LevelSymbol,
    output: OutputSymbol,
}

#[derive(Arbitrary, Debug)]
struct UdpDef {
    udp_type: UdpType,
    input_count: u8,
    rows: Vec<TableRow>,
    initial_val: Option<bool>,
}

impl UdpDef {
    fn to_verilog(&self, module_name: &str) -> String {
        let num_inputs = (self.input_count % 8) + 1;

        let inputs: Vec<String> = (0..num_inputs).map(|i| format!("i{}", i)).collect();

        let port_list = format!("out, {}", inputs.join(", "));

        let mut s = String::new();
        s.push_str(&format!("primitive {} ({});\n", module_name, port_list));

        if self.udp_type == UdpType::Sequential {
            s.push_str("  output reg out;\n");
        } else {
            s.push_str("  output out;\n");
        }

        s.push_str(&format!("  input {};\n", inputs.join(", ")));

        if let (UdpType::Sequential, Some(val)) = (self.udp_type, self.initial_val) {
            let bit = if val { 1 } else { 0 };
            s.push_str(&format!("  initial out = 1'b{};\n", bit));
        }

        s.push_str("  table\n");

        for row in &self.rows {
            let mut edge_seen = false;
            for i in 0..num_inputs {
                let sym = row
                    .inputs
                    .get(i as usize)
                    .unwrap_or(&InputSymbol::Level(LevelSymbol::X));

                let safe_sym = match (self.udp_type, sym) {
                    // Block edge transitions in combinational UDPs
                    (UdpType::Combinational, InputSymbol::Edge(_)) => {
                        InputSymbol::Level(LevelSymbol::Question)
                    }
                    (UdpType::Sequential, InputSymbol::Edge(_)) if edge_seen => {
                        InputSymbol::Level(LevelSymbol::Question)
                    }
                    (UdpType::Sequential, InputSymbol::Edge(_)) => {
                        edge_seen = true;
                        *sym
                    }
                    _ => *sym,
                };
                write!(s, "{} ", safe_sym).unwrap();
            }

            s.push_str(": ");

            if self.udp_type == UdpType::Sequential {
                write!(s, "{} : ", row.current_state).unwrap();
            }

            let out_char = match (self.udp_type, row.output) {
                (UdpType::Combinational, OutputSymbol::NoChange) => OutputSymbol::X,
                (_, out) => out,
            };

            s.push_str(&format!("{};\n", out_char));
        }

        s.push_str("  endtable\n");
        s.push_str("endprimitive\n");
        s
    }

    fn generate_testbench(&self, module_name: &str) -> String {
        let num_inputs = (self.input_count % 8) + 1;
        let mut s = String::new();

        s.push_str("`ifdef YOSYS\n");
        s.push_str("module tb(input clk);\n");
        s.push_str("`else\n");
        s.push_str("module tb;\n");
        s.push_str("  reg clk;\n");
        s.push_str("`endif\n");

        s.push_str(&format!(
            "  (* keep = 1 *) reg [{}:0] in_vec;\n",
            num_inputs - 1
        ));
        s.push_str("  (* keep = 1 *) wire out;\n");

        let input_connections: Vec<String> =
            (0..num_inputs).map(|i| format!("in_vec[{}]", i)).collect();
        s.push_str(&format!(
            "  {} dut (out, {});\n",
            module_name,
            input_connections.join(", ")
        ));

        s.push_str("  always @(posedge clk) begin\n");
        s.push_str("    in_vec <= in_vec + 1;\n");
        s.push_str("  end\n\n");

        s.push_str("`ifndef YOSYS\n");
        s.push_str("  initial begin\n");
        s.push_str("    clk = 0;\n");
        s.push_str("    in_vec = 0;\n");
        s.push_str("    $dumpfile(\"icarus.vcd\");\n");
        s.push_str("    $dumpvars(0, tb);\n");
        s.push_str("    #1000 $finish;\n");
        s.push_str("  end\n");
        s.push_str("  always #5 clk = ~clk;\n");
        s.push_str("`else\n");
        // Ensure Yosys `sim` knows the starting state of the register
        s.push_str("  initial in_vec = 0;\n");
        s.push_str("`endif\n");

        s.push_str("endmodule\n");
        s
    }
}

fn main() {
    let mut rng = rand::thread_rng();
    let mut iter_count = 0;

    println!("Starting UDP fuzzing loop...");

    loop {
        let mut raw_data = [0u8; 1024];
        rng.fill(&mut raw_data);
        let mut unstructured = Unstructured::new(&raw_data);

        if let Ok(udp) = UdpDef::arbitrary(&mut unstructured) {
            if run_test(&udp) {
                iter_count += 1;
                if iter_count % 100 == 0 {
                    println!("Processed {} iterations...", iter_count);
                    break;
                }
            }
        }
    }
}

fn run_test(udp: &UdpDef) -> bool {
    let module_name = "fuzz_udp";
    let udp_verilog = udp.to_verilog(module_name);
    let tb_verilog = udp.generate_testbench(module_name);
    let full_source = format!("{}\n{}", udp_verilog, tb_verilog);

    // Create an isolated temporary directory for all tool artifacts
    let temp_dir = tempfile::tempdir().expect("Failed to create temp dir");
    let dir_path = temp_dir.path();

    let v_path = dir_path.join("fuzz_udp.v");
    fs::write(&v_path, &full_source).expect("Failed to write Verilog");

    // 1. Compile with Icarus
    let iverilog_out = std::process::Command::new("iverilog")
        .current_dir(dir_path) // Run strictly inside the temp folder
        .arg("-o")
        .arg("test.vvp")
        .arg("fuzz_udp.v")
        .output();

    if let Ok(res) = iverilog_out {
        if !res.status.success() {
            return false; // Skip invalid primitives
        }
    } else {
        panic!("iverilog missing. Is it on your PATH?");
    }

    // 2. Simulate with Icarus
    let vvp_out = std::process::Command::new("vvp")
        .current_dir(dir_path)
        .arg("test.vvp")
        .output()
        .expect("Failed to execute vvp");

    // Catch cases where Icarus aborts at runtime due to semantic UDP conflicts
    if !vvp_out.status.success() {
        return false;
    }

    // 3. Simulate with Yosys
    let yosys_script = "read_verilog -DYOSYS=1 fuzz_udp.v; hierarchy -top tb; prep; sim -clock clk -n 100 -vcd yosys.vcd";
    std::process::Command::new("yosys")
        .current_dir(dir_path)
        .arg("-q")
        .arg("-p")
        .arg(yosys_script)
        .output()
        .expect("Failed to run yosys");

    // 4. Extract and Compare Signatures
    let golden_vcd = fs::read_to_string(dir_path.join("icarus.vcd")).unwrap_or_default();
    let yosys_vcd = fs::read_to_string(dir_path.join("yosys.vcd")).unwrap_or_default();

    let clean_golden = extract_vcd_signature(&golden_vcd);
    let clean_yosys = extract_vcd_signature(&yosys_vcd);

    if clean_golden != clean_yosys {
        // We found a mismatch! Rescue the artifacts from the temp directory.
        let _ = fs::copy(dir_path.join("fuzz_udp.v"), "fuzz_fail_dump.v");
        let _ = fs::write("icarus.dump", &clean_golden);
        let _ = fs::write("yosys.dump", &clean_yosys);

        panic!(
            "\nMismatch found!\nUDP Type: {:?}\nArtifacts copied to working directory. Review 'fuzz_fail_dump.v', 'icarus.dump', and 'yosys.dump'.\n",
            udp.udp_type
        );
    }

    true // Test passed, temp folder will be automatically deleted here
}

// A recursive helper to dig through nested scopes to find variables
fn extract_vars(items: &[ScopeItem], id_to_name: &mut HashMap<vcd::IdCode, String>) {
    for item in items {
        match item {
            ScopeItem::Var(var) => {
                // Strip bracketed array widths (e.g. "in_vec [4:0]" -> "in_vec")
                let name = var.reference.split('[').next().unwrap().trim().to_string();
                id_to_name.insert(var.code, name);
            }
            ScopeItem::Scope(scope) => {
                extract_vars(&scope.items, id_to_name);
            }
            _ => {}
        }
    }
}

fn extract_vcd_signature(vcd_data: &str) -> String {
    let mut parser = Parser::new(Cursor::new(vcd_data.as_bytes()));
    let mut id_to_name = HashMap::new();
    let mut current_state: HashMap<String, String> = HashMap::new();
    let mut history = Vec::new();

    // Dig recursively through the VCD header to map all tracked variables
    if let Ok(header) = parser.parse_header() {
        extract_vars(&header.items, &mut id_to_name);
    }

    let mut current_time = 0u64;

    let mut record_state = |state: &HashMap<String, String>, history: &mut Vec<String>| {
        let in_val = state
            .get("in_vec")
            .cloned()
            .unwrap_or_else(|| "x".to_string());
        let out_val = state.get("out").cloned().unwrap_or_else(|| "x".to_string());
        let state_str = format!("in:{} out:{}", in_val, out_val);

        if history.last() != Some(&state_str) {
            history.push(state_str);
        }
    };

    for cmd_res in parser {
        if let Ok(cmd) = cmd_res {
            match cmd {
                Command::Timestamp(t) => {
                    if t > current_time {
                        record_state(&current_state, &mut history);
                        current_time = t;
                    }
                }
                Command::ChangeScalar(id, val) => {
                    if let Some(name) = id_to_name.get(&id) {
                        current_state.insert(name.clone(), format!("{}", val));
                    }
                }
                Command::ChangeVector(id, vals) => {
                    if let Some(name) = id_to_name.get(&id) {
                        let mut s = String::new();
                        for v in &vals {
                            s.push(match v {
                                Value::V0 => '0',
                                Value::V1 => '1',
                                Value::X => 'x',
                                Value::Z => 'z',
                            });
                        }

                        let norm = if s.contains('x') || s.contains('X') {
                            "x".to_string()
                        } else {
                            let trimmed = s.trim_start_matches('0');
                            if trimmed.is_empty() {
                                "0".to_string()
                            } else {
                                trimmed.to_string()
                            }
                        };

                        current_state.insert(name.clone(), norm);
                    }
                }
                _ => {}
            }
        }
    }

    record_state(&current_state, &mut history);
    history.join("\n")
}
