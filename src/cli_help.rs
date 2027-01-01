//! Command usage and JSON discovery are rendered from the same descriptions.
use serde::Serialize;
use serde_json::json;

const COMMANDS: [&str; 8] = [
    "modules", "guide", "schema", "sweep", "check", "info", "preview", "build",
];

#[derive(Serialize)]
struct Argument {
    name: &'static str,
    required: bool,
    default: Option<&'static str>,
    choices: Vec<&'static str>,
    description: &'static str,
}

#[derive(Serialize)]
struct Flag {
    names: &'static [&'static str],
    value_name: Option<&'static str>,
    required: bool,
    repeatable: bool,
    default: Option<&'static str>,
    choices: Vec<&'static str>,
    description: &'static str,
}

impl Flag {
    fn new(
        names: &'static [&'static str],
        value_name: Option<&'static str>,
        description: &'static str,
    ) -> Self {
        Self {
            names,
            value_name,
            required: false,
            repeatable: false,
            default: if value_name.is_none() {
                Some("false")
            } else {
                None
            },
            choices: Vec::new(),
            description,
        }
    }

    fn syntax(&self, names: &str) -> String {
        match self.value_name {
            Some(value) => format!("{names} {value}"),
            None => names.to_owned(),
        }
    }

    fn usage(&self) -> String {
        bracket(self.syntax(self.names[0]), self.required)
    }
}

#[derive(Serialize)]
struct Command {
    name: &'static str,
    description: &'static str,
    available: bool,
    usage: String,
    arguments: Vec<Argument>,
    options: Vec<Flag>,
    examples: Vec<String>,
}

fn bracket(value: String, required: bool) -> String {
    if required {
        value
    } else {
        format!("[{value}]")
    }
}

fn common_flags() -> Vec<Flag> {
    vec![
        Flag::new(
            &["-h", "--help"],
            None,
            "Show help without evaluating a design.",
        ),
        Flag::new(&["--json"], None, "Emit a JSON report instead of text."),
    ]
}

fn describe(name: &str) -> Option<Command> {
    let name = *COMMANDS.iter().find(|&&command| command == name)?;
    let mut options = Vec::new();
    let mut arguments = Vec::new();
    let available = name != "preview" || cfg!(feature = "brep");
    if matches!(name, "guide" | "schema") {
        arguments.push(Argument {
            name: "MODULE",
            required: name == "schema",
            default: (name == "guide").then_some(ardor_cad::DEFAULT_MODULE.name),
            choices: ardor_cad::MODULES.iter().map(|m| m.name).collect(),
            description: "Linked module to inspect.",
        });
        if name == "schema" {
            options.push(Flag::new(
                &["--operation"],
                Some("NAME"),
                "Limit signatures to one operation.",
            ));
        }
    } else if name != "modules" {
        arguments.push(Argument {
            name: "FILE",
            required: true,
            default: None,
            choices: Vec::new(),
            description: if name == "sweep" {
                "Project entry file; keep imported files together."
            } else {
                "Source path, or - for self-contained source on stdin."
            },
        });
    }

    if matches!(name, "preview" | "build") {
        let mut output = Flag::new(
            &["-o", "--output"],
            Some(if name == "preview" {
                "VIEW.png"
            } else {
                "OUTPUT"
            }),
            "Required output path. By default the file must be new.",
        );
        output.required = true;
        options.push(output);
        options.push(Flag::new(
            &["--force"],
            None,
            "Replace a regular output file only after validation and encoding succeed.",
        ));
    }
    if name == "preview" {
        let mut view = Flag::new(&["--view"], Some("NAME"), "Named orthographic camera.");
        view.default = Some("isometric");
        #[cfg(feature = "brep")]
        view.choices.extend(ardor_cad::mechanics::View::names());
        options.extend([
            view,
            Flag::new(
                &["--mm-per-pixel"],
                Some("MM"),
                "Set a fixed positive scale. The default fits the design.",
            ),
            Flag::new(
                &["--center-mm"],
                Some("X,Y"),
                "Set the image centre in mm, positive right and down.",
            ),
        ]);
    }
    if matches!(name, "preview" | "build" | "check" | "info") {
        let mut set = Flag::new(
            &["--set"],
            Some("NAME=VALUE"),
            "Override a parameter for this invocation; use its native unit (mm for lengths).",
        );
        set.repeatable = true;
        options.extend([
            set,
            Flag::new(
                &["--pose"],
                Some("NAME"),
                "Select a named assembly pose; defaults to rest. Requires a project file.",
            ),
            Flag::new(&["--strict"], None, "Treat every warning as an error."),
        ]);
    }
    options.extend(common_flags());
    let mut usage = format!("acl {name}");
    for argument in &arguments {
        usage.push_str(&format!(
            " {}",
            bracket(argument.name.to_owned(), argument.required)
        ));
    }
    for option in &options {
        usage.push_str(&format!(" {}", option.usage()));
    }
    let file = if cfg!(feature = "brep") {
        "examples/jig.acl"
    } else {
        "examples/xiao/carrier.acl"
    };
    let example = |suffix: &str| format!("acl {name}{suffix}");
    let (description, examples) = match name {
        "modules" => (
            "List linked modules, their capabilities and supported outputs.",
            vec![example(" --json")],
        ),
        "guide" => (
            "Read the guide for a linked module.",
            vec![example(&format!(
                " {} --json",
                ardor_cad::DEFAULT_MODULE.name
            ))],
        ),
        "schema" => (
            "List operation signatures for a linked module.",
            vec![example(&format!(
                " {} --json",
                ardor_cad::DEFAULT_MODULE.name
            ))],
        ),
        "sweep" => (
            "Test each distinct parameter-range endpoint independently.",
            vec![example(&format!(" {file} --json"))],
        ),
        "check" => (
            "Compile a design and run its declared checks.",
            vec![example(&format!(" {file} --strict --json"))],
        ),
        "info" => (
            "Inspect dimensions, parameters and verification results.",
            vec![example(&format!(" {file} --json"))],
        ),
        "preview" => (
            "Render a checked pose offline as a PNG; requires brep.",
            vec![example(" examples/jig.acl --view top -o jig.png")],
        ),
        "build" => (
            "Compile and export; see acl modules --json for available formats.",
            vec![example(&format!(
                " {file} -o {}",
                if cfg!(feature = "brep") {
                    "jig.step"
                } else {
                    "carrier.kicad_pcb"
                }
            ))],
        ),
        _ => unreachable!(),
    };
    Some(Command {
        name,
        description,
        available,
        usage,
        arguments,
        options,
        examples,
    })
}

fn extras(default: Option<&str>, choices: &[&str], repeatable: bool) -> String {
    let mut notes = Vec::new();
    if let Some(value) = default {
        notes.push(format!("default: {value}"));
    }
    if !choices.is_empty() {
        notes.push(format!("choices: {}", choices.join(", ")));
    }
    if repeatable {
        notes.push("repeatable".to_owned());
    }
    if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join("; "))
    }
}

fn print_flags(flags: &[Flag]) {
    for flag in flags {
        println!(
            "  {}\n      {}{}",
            flag.syntax(&flag.names.join(", ")),
            flag.description,
            extras(flag.default, &flag.choices, flag.repeatable),
        );
    }
}

pub fn show(name: Option<&str>, as_json: bool) {
    if let Some(command) = name.and_then(describe) {
        if as_json {
            println!(
                "{}",
                json!({"ok":true,"help":{"schema_version":1,"command":command}})
            );
            return;
        }
        println!("{}\n\nUsage: {}", command.description, command.usage);
        if !command.available {
            println!("This command is unavailable in this build.");
        }
        if !command.arguments.is_empty() {
            println!("\nArguments:");
            for argument in &command.arguments {
                println!(
                    "  {}\n      {}{}",
                    argument.name,
                    argument.description,
                    extras(argument.default, &argument.choices, false)
                );
            }
        }
        println!("\nOptions:");
        print_flags(&command.options);
        println!("\nExamples:");
        for example in &command.examples {
            println!("  {example}");
        }
        return;
    }

    let commands: Vec<_> = COMMANDS.iter().filter_map(|name| describe(name)).collect();
    let mut options = common_flags();
    options.push(Flag::new(
        &["-V", "--version"],
        None,
        "Report the compiler version.",
    ));
    let usage = "acl [COMMAND] [OPTIONS]";
    let description = "ACL • Agent CAD Language";
    if as_json {
        println!(
            "{}",
            json!({"ok":true,"help":{"schema_version":1,"description":description,"usage":usage,"options":options,"commands":commands}})
        );
    } else {
        println!("{description}\n\nUsage: {usage}\n\nCommands:");
        for command in commands {
            println!("  {}\n      {}", command.usage, command.description);
        }
        println!("\nOptions:");
        print_flags(&options);
        println!("\nUse acl COMMAND --help for command-specific arguments and examples.");
    }
}

/// Recognize standalone help flags before doing I/O. A token consumed as the
/// value of another option isn't a help request (e.g. -o --help).
pub fn requested(command: &str, args: impl Iterator<Item = impl AsRef<str>>) -> bool {
    let Some(spec) = describe(command) else {
        return false;
    };
    let mut value = false;
    for arg in args {
        if value {
            value = false;
            continue;
        }
        let token = arg.as_ref();
        if matches!(token, "-h" | "--help") {
            return true;
        }
        value = spec
            .options
            .iter()
            .any(|flag| flag.value_name.is_some() && flag.names.contains(&token));
    }
    false
}
