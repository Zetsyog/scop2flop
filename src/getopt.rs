//! Command-line parsing with the behaviour and messages of GNU getopt_long:
//! options and operands may be mixed, short options may be grouped and take
//! their argument attached or separate, long options may be abbreviated and
//! take "--name=value" or "--name value", and "--" ends the options.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HasArg {
    No,
    Required,
}

pub struct LongOpt {
    pub name: &'static str,
    pub has_arg: HasArg,
    pub val: char,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Arg {
    /// An option and its argument.
    Opt(char, Option<String>),
    /// An invalid option, with the message to print.
    Error(String),
}

pub struct Parser<'a> {
    prog: &'a str,
    args: Vec<String>,
    /// next argument to look at
    index: usize,
    /// position in a group of short options, 0 if none
    group: usize,
    shorts: &'a str,
    longs: &'a [LongOpt],
    operands: Vec<String>,
}

impl<'a> Parser<'a> {
    pub fn new(prog: &'a str, args: Vec<String>, shorts: &'a str, longs: &'a [LongOpt]) -> Self {
        Parser {
            prog,
            args,
            index: 0,
            group: 0,
            shorts,
            longs,
            operands: Vec::new(),
        }
    }

    /// The operands, once every option has been returned.
    pub fn operands(self) -> Vec<String> {
        self.operands
    }

    fn short_has_arg(&self, c: char) -> Option<HasArg> {
        let i = self.shorts.find(c)?;
        Some(if self.shorts[i + c.len_utf8()..].starts_with(':') {
            HasArg::Required
        } else {
            HasArg::No
        })
    }

    fn short(&mut self) -> Arg {
        let arg = &self.args[self.index];
        let c = arg[self.group..].chars().next().unwrap();
        self.group += c.len_utf8();
        let rest = arg[self.group..].to_string();
        if rest.is_empty() {
            self.group = 0;
            self.index += 1;
        }
        let has_arg = if c == ':' {
            None
        } else {
            self.short_has_arg(c)
        };
        match has_arg {
            None => Arg::Error(format!("{}: invalid option -- '{c}'", self.prog)),
            Some(HasArg::No) => Arg::Opt(c, None),
            Some(HasArg::Required) => {
                if !rest.is_empty() {
                    self.group = 0;
                    self.index += 1;
                    Arg::Opt(c, Some(rest))
                } else if self.index < self.args.len() {
                    self.index += 1;
                    Arg::Opt(c, Some(self.args[self.index - 1].clone()))
                } else {
                    Arg::Error(format!(
                        "{}: option requires an argument -- '{c}'",
                        self.prog
                    ))
                }
            }
        }
    }

    fn long(&mut self) -> Arg {
        let arg = self.args[self.index].clone();
        self.index += 1;
        let body = &arg[2..];
        let (name, value) = match body.split_once('=') {
            Some((n, v)) => (n, Some(v.to_string())),
            None => (body, None),
        };
        let opt = match self.longs.iter().find(|o| o.name == name) {
            Some(o) => o,
            None => {
                let matches: Vec<&LongOpt> = self
                    .longs
                    .iter()
                    .filter(|o| o.name.starts_with(name))
                    .collect();
                match matches.as_slice() {
                    [] => return Arg::Error(format!("{}: unrecognized option '{arg}'", self.prog)),
                    [o] => *o,
                    _ => {
                        let list: String =
                            matches.iter().map(|o| format!(" '--{}'", o.name)).collect();
                        return Arg::Error(format!(
                            "{}: option '{arg}' is ambiguous; possibilities:{list}",
                            self.prog
                        ));
                    }
                }
            }
        };
        match (opt.has_arg, value) {
            (HasArg::No, Some(_)) => Arg::Error(format!(
                "{}: option '--{}' doesn't allow an argument",
                self.prog, opt.name
            )),
            (HasArg::No, None) => Arg::Opt(opt.val, None),
            (HasArg::Required, Some(v)) => Arg::Opt(opt.val, Some(v)),
            (HasArg::Required, None) => {
                if self.index < self.args.len() {
                    self.index += 1;
                    Arg::Opt(opt.val, Some(self.args[self.index - 1].clone()))
                } else {
                    Arg::Error(format!(
                        "{}: option '--{}' requires an argument",
                        self.prog, opt.name
                    ))
                }
            }
        }
    }
}

impl Iterator for Parser<'_> {
    type Item = Arg;

    fn next(&mut self) -> Option<Arg> {
        if self.group > 0 {
            return Some(self.short());
        }
        while self.index < self.args.len() {
            let arg = &self.args[self.index];
            if arg == "--" {
                self.operands.extend(self.args.drain(self.index + 1..));
                self.index = self.args.len();
                return None;
            }
            if arg.starts_with("--") {
                return Some(self.long());
            }
            if arg.starts_with('-') && arg.len() > 1 {
                self.group = 1;
                return Some(self.short());
            }
            self.operands.push(arg.clone());
            self.index += 1;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONGS: &[LongOpt] = &[
        LongOpt {
            name: "frontend",
            has_arg: HasArg::Required,
            val: 'f',
        },
        LongOpt {
            name: "fma",
            has_arg: HasArg::No,
            val: 'F',
        },
        LongOpt {
            name: "verbose",
            has_arg: HasArg::No,
            val: 'v',
        },
    ];

    fn parse(args: &[&str]) -> (Vec<Arg>, Vec<String>) {
        let mut p = Parser::new(
            "p",
            args.iter().map(|s| s.to_string()).collect(),
            "f:w:v",
            LONGS,
        );
        let opts: Vec<Arg> = p.by_ref().collect();
        (opts, p.operands())
    }

    fn opt(c: char, v: Option<&str>) -> Arg {
        Arg::Opt(c, v.map(str::to_string))
    }

    #[test]
    fn permutes_and_groups() {
        let (o, rest) = parse(&[
            "a.c",
            "-vfpet",
            "N=1",
            "-w",
            "x=1",
            "--front=clan",
            "--fma",
            "--",
            "-v",
        ]);
        assert_eq!(
            o,
            vec![
                opt('v', None),
                opt('f', Some("pet")),
                opt('w', Some("x=1")),
                opt('f', Some("clan")),
                opt('F', None)
            ]
        );
        assert_eq!(rest, ["a.c", "N=1", "-v"]);
    }

    #[test]
    fn errors() {
        assert_eq!(
            parse(&["-x"]).0,
            vec![Arg::Error("p: invalid option -- 'x'".into())]
        );
        assert_eq!(
            parse(&["-w"]).0,
            vec![Arg::Error("p: option requires an argument -- 'w'".into())]
        );
        assert_eq!(
            parse(&["--bogus=1"]).0,
            vec![Arg::Error("p: unrecognized option '--bogus=1'".into())]
        );
        assert_eq!(
            parse(&["--f"]).0,
            vec![Arg::Error(
                "p: option '--f' is ambiguous; possibilities: '--frontend' '--fma'".into()
            )]
        );
        assert_eq!(
            parse(&["--fma=1"]).0,
            vec![Arg::Error(
                "p: option '--fma' doesn't allow an argument".into()
            )]
        );
        assert_eq!(
            parse(&["--frontend"]).0,
            vec![Arg::Error(
                "p: option '--frontend' requires an argument".into()
            )]
        );
        assert_eq!(parse(&["-"]).1, ["-"]);
    }
}
