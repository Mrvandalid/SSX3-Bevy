//! The Luno virtual machine (`luno_run`, `0x222818`), transcribed: typed
//! 12-byte values in registers, tables, script functions and native calls
//! with tagged arguments. Spec: `docs/code/scripts.md`.

use std::sync::{Arc, Mutex};

use ssx3_formats::world::script::Script;

/// A value: the game's 8-byte value and u32 type (0 nil, 1 integer, 2 float,
/// 3 an integer kind compared unsigned, 4 a table, 5 a function).
#[derive(Debug, Clone, Default)]
pub enum Value {
    #[default]
    Nil,
    Int(i32),
    Float(f32),
    Kind(u32),
    Table(Arc<Mutex<Table>>),
    Func(FuncRef),
}

/// A function of a script: the script's index among the location's and the
/// function's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FuncRef {
    pub script: usize,
    pub func: u32,
}

impl Value {
    pub fn new_table() -> Value {
        Value::Table(Arc::new(Mutex::new(Table::default())))
    }

    fn type_id(&self) -> u32 {
        match self {
            Value::Nil => 0,
            Value::Int(_) => 1,
            Value::Float(_) => 2,
            Value::Kind(_) => 3,
            Value::Table(_) => 4,
            Value::Func(_) => 5,
        }
    }

    /// The value word as the game holds it.
    fn raw(&self) -> u32 {
        match *self {
            Value::Int(v) => v as u32,
            Value::Float(v) => v.to_bits(),
            Value::Kind(v) => v,
            _ => 0,
        }
    }

    /// `jt`/`jf`: nil is false, numbers by being non-zero, the rest true.
    pub fn truthy(&self) -> bool {
        match *self {
            Value::Nil => false,
            Value::Int(v) => v != 0,
            Value::Float(v) => v != 0.0,
            Value::Kind(v) => v != 0,
            _ => true,
        }
    }

    /// As an integer (floats truncated), for natives.
    pub fn as_int(&self) -> Option<i32> {
        match *self {
            Value::Int(v) => Some(v),
            Value::Kind(v) => Some(v as i32),
            Value::Float(v) => Some(v as i32),
            _ => None,
        }
    }

    /// As a float (integers converted), for natives.
    pub fn as_float(&self) -> Option<f32> {
        match *self {
            Value::Float(v) => Some(v),
            Value::Int(v) => Some(v as f32),
            Value::Kind(v) => Some(v as f32),
            _ => None,
        }
    }
}

/// The comparisons (ops 3–8): the same type compares the value words as
/// signed integers (floats too); a float against an integer as floats; an
/// integer against a float with the float truncated; an integer against a
/// kind unsigned; anything else is false.
fn compare(b: &Value, c: &Value, op: fn(i64, i64) -> bool, fop: fn(f32, f32) -> bool) -> bool {
    match (b, c) {
        _ if b.type_id() == c.type_id() => op(b.raw() as i32 as i64, c.raw() as i32 as i64),
        (Value::Float(x), Value::Int(y)) => fop(*x, *y as f32),
        (Value::Int(x), Value::Float(y)) => op(*x as i64, *y as i32 as i64),
        (Value::Int(x), Value::Kind(y)) => op(*x as u32 as i64, *y as i64),
        _ => false,
    }
}

/// The arithmetic (ops 0xC–0xF): the result takes B's type when B and C are
/// integers or floats (C converted to it); two kinds give a kind; else nil.
fn arith(b: &Value, c: &Value, int: fn(i32, i32) -> Option<i32>, float: fn(f32, f32) -> f32) -> Value {
    match (b, c) {
        (Value::Float(x), Value::Float(y)) => Value::Float(float(*x, *y)),
        (Value::Int(x), Value::Int(y)) => int(*x, *y).map_or(Value::Nil, Value::Int),
        (Value::Kind(x), Value::Kind(y)) => int(*x as i32, *y as i32).map_or(Value::Nil, |v| Value::Kind(v as u32)),
        (Value::Float(x), Value::Int(y)) => Value::Float(float(*x, *y as f32)),
        (Value::Int(x), Value::Float(y)) => int(*x, *y as i32).map_or(Value::Nil, Value::Int),
        _ => Value::Nil,
    }
}

/// A table (`cLunoTable`): keys compared as the comparisons do (a float key
/// matches an integer one of the same value); setting nil removes.
#[derive(Debug, Default)]
pub struct Table {
    entries: Vec<(Value, Value)>,
}

fn key_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        _ if a.type_id() == b.type_id() => a.raw() == b.raw(),
        (Value::Float(x), Value::Int(y)) | (Value::Int(y), Value::Float(x)) => *x == *y as f32,
        (Value::Kind(x), Value::Int(y)) | (Value::Int(y), Value::Kind(x)) => *x == *y as u32,
        _ => false,
    }
}

impl Table {
    /// `0x225290`.
    pub fn get(&self, key: &Value) -> Value {
        self.entries.iter().find(|(k, _)| key_eq(k, key)).map(|(_, v)| v.clone()).unwrap_or_default()
    }

    /// `0x225380`: a nil key does nothing.
    pub fn set(&mut self, key: Value, value: Value) {
        if matches!(key, Value::Nil) {
            return;
        }
        let at = self.entries.iter().position(|(k, _)| key_eq(k, &key));
        match (at, value) {
            (Some(i), Value::Nil) => {
                self.entries.remove(i);
            }
            (Some(i), v) => self.entries[i].1 = v,
            (None, Value::Nil) => {}
            (None, v) => self.entries.push((key, v)),
        }
    }
}

/// A native call's argument: the parameter it sets (its tag) and the value.
#[derive(Debug, Clone)]
pub struct Arg {
    pub tag: u8,
    pub value: Value,
}

/// What runs the natives (the table at `0x441B38`).
pub trait Host {
    fn native(&mut self, index: u8, args: &[Arg]) -> Value;
}

/// Calls are cut off past this depth, and runs past this many instructions
/// (the game has no limit; a loop that never ends would hang it).
const MAX_DEPTH: usize = 32;
const MAX_STEPS: usize = 1_000_000;

/// Runs `func` of script `script` (`luno_call`, `0x222500`; `0x222690` from
/// a script): register 0 the environment `env`, register 1 the argument;
/// returns the result.
pub fn call(scripts: &[Script], f: FuncRef, env: &Value, arg: Value, host: &mut dyn Host) -> Value {
    let mut steps = 0;
    run(scripts, f, env, arg, host, 0, &mut steps)
}

fn run(scripts: &[Script], f: FuncRef, env: &Value, arg: Value, host: &mut dyn Host, depth: usize, steps: &mut usize) -> Value {
    let Some(script) = scripts.get(f.script) else { return Value::Nil };
    let (Some(func), Some(first)) = (script.functions.get(f.func as usize), script.functions.first()) else { return Value::Nil };
    if depth > MAX_DEPTH {
        return Value::Nil;
    }
    // The register count is function 0's, whichever runs (`0x222690`).
    let mut r: Vec<Value> = vec![Value::Nil; (first.registers as usize).max(2)];
    r[0] = env.clone();
    r[1] = arg;
    let mut args: Vec<Arg> = Vec::with_capacity(func.args as usize);
    let code = &script.code;
    let mut pc = func.start as usize;
    let mut result = Value::Nil;
    let reg = |r: &Vec<Value>, i: u32| r.get(i as usize).cloned().unwrap_or_default();
    while pc < code.len() {
        *steps += 1;
        if *steps > MAX_STEPS {
            break;
        }
        let w = code[pc];
        let (op, a, b, c) = (w & 0xFF, (w >> 8) & 0xFF, (w >> 16) & 0xFF, w >> 24);
        let next = code.get(pc + 1).copied().unwrap_or(0);
        pc += 1;
        let set = |r: &mut Vec<Value>, i: u32, v: Value| {
            if let Some(slot) = r.get_mut(i as usize) {
                *slot = v;
            }
        };
        match op {
            0x00 => pc = (w >> 16) as usize,
            0x01 if reg(&r, a).truthy() => pc = (w >> 16) as usize,
            0x02 if !reg(&r, a).truthy() => pc = (w >> 16) as usize,
            0x01 | 0x02 => {}
            0x03..=0x08 => {
                let (x, y) = (reg(&r, b), reg(&r, c));
                let v = match op {
                    0x03 => compare(&x, &y, |p, q| p == q, |p, q| p == q),
                    0x04 => compare(&x, &y, |p, q| p != q, |p, q| p != q),
                    0x05 => compare(&x, &y, |p, q| p >= q, |p, q| p >= q),
                    0x06 => compare(&x, &y, |p, q| p > q, |p, q| p > q),
                    0x07 => compare(&x, &y, |p, q| p <= q, |p, q| p <= q),
                    _ => compare(&x, &y, |p, q| p < q, |p, q| p < q),
                };
                set(&mut r, a, Value::Int(i32::from(v)));
            }
            0x09 => {
                let (x, y) = (reg(&r, b), reg(&r, c));
                let v = match (&x, &y) {
                    (_, Value::Nil) => !matches!(x, Value::Nil) && x.raw() != 0,
                    (Value::Nil, _) => false,
                    _ => x.raw() != 0 || y.raw() != 0,
                };
                set(&mut r, a, Value::Int(i32::from(v)));
            }
            0x0A => {
                let (x, y) = (reg(&r, b), reg(&r, c));
                let v = !matches!(x, Value::Nil) && !matches!(y, Value::Nil) && x.raw() != 0 && y.raw() != 0;
                set(&mut r, a, Value::Int(i32::from(v)));
            }
            0x0B | 0x13 => {
                let v = reg(&r, b);
                set(&mut r, a, v);
            }
            0x0C..=0x0F => {
                let (x, y) = (reg(&r, b), reg(&r, c));
                let v = match op {
                    0x0C => arith(&x, &y, |p, q| Some(p.wrapping_add(q)), |p, q| p + q),
                    0x0D => arith(&x, &y, |p, q| Some(p.wrapping_sub(q)), |p, q| p - q),
                    0x0E => arith(&x, &y, |p, q| Some(p.wrapping_mul(q)), |p, q| p * q),
                    // The integer divide traps on 0 in the game.
                    _ => arith(&x, &y, |p, q| p.checked_div(q), |p, q| p / q),
                };
                set(&mut r, a, v);
            }
            0x10 | 0x1E => set(&mut r, a, Value::Nil),
            0x11 => {
                let v = match (reg(&r, b), reg(&r, c)) {
                    (Value::Int(x), Value::Int(y)) => x.checked_rem(y).map_or(Value::Nil, Value::Int),
                    _ => Value::Nil,
                };
                set(&mut r, a, v);
            }
            0x12 | 0x1C => {
                if let Value::Table(t) = reg(&r, a) {
                    t.lock().unwrap_or_else(|e| e.into_inner()).set(reg(&r, b), reg(&r, c));
                }
                if op == 0x1C
                    && let Some(Value::Int(n)) = r.get_mut(b as usize)
                {
                    *n += 1;
                }
            }
            0x14 => {
                set(&mut r, a, Value::Kind(next));
                pc += 1;
            }
            0x15 | 0x16 => {
                set(&mut r, a, Value::Int(next as i32));
                pc += 1;
            }
            0x17 => {
                set(&mut r, a, Value::Float(f32::from_bits(next)));
                pc += 1;
            }
            0x18 => {
                let v = match reg(&r, b) {
                    Value::Table(t) => t.lock().unwrap_or_else(|e| e.into_inner()).get(&reg(&r, c)),
                    _ => Value::Nil,
                };
                set(&mut r, a, v);
            }
            0x19 => set(&mut r, a, Value::new_table()),
            0x1B => {
                if let Value::Func(g) = reg(&r, b) {
                    let v = run(scripts, g, &r[0].clone(), reg(&r, c), host, depth + 1, steps);
                    set(&mut r, a, v);
                }
            }
            0x1D => {
                set(&mut r, a, Value::Func(FuncRef { script: f.script, func: next }));
                pc += 1;
            }
            0x1F => {
                result = reg(&r, a);
                break;
            }
            0x20 => args.push(Arg { tag: a as u8, value: reg(&r, b) }),
            0x21 => {
                let n = (c as usize).min(args.len());
                let taken = args.split_off(args.len() - n);
                let v = host.native(b as u8, &taken);
                set(&mut r, a, v);
            }
            0x22 => {
                let v = match reg(&r, b) {
                    Value::Int(x) => Value::Int(i32::from(x == 0)),
                    Value::Float(x) => Value::Int(i32::from(x == 0.0)),
                    _ => Value::Nil,
                };
                set(&mut r, a, v);
            }
            0x23 => {
                let v = match reg(&r, b) {
                    Value::Int(x) => Value::Int(x.wrapping_neg()),
                    Value::Float(x) => Value::Float(-x),
                    _ => Value::Nil,
                };
                set(&mut r, a, v);
            }
            0x24 => {
                // While R[A] is within R[B] (by the step's sign) it steps
                // and jumps to the next word; else it goes on past it.
                let (x, limit, step) = (reg(&r, a), reg(&r, b), reg(&r, c));
                let down = compare(&step, &Value::Float(0.0), |p, q| p < q, |p, q| p < q);
                let within = if down { compare(&limit, &x, |p, q| p <= q, |p, q| p <= q) } else { compare(&x, &limit, |p, q| p <= q, |p, q| p <= q) };
                if within {
                    let v = arith(&x, &step, |p, q| Some(p.wrapping_add(q)), |p, q| p + q);
                    set(&mut r, a, v);
                    pc = next as usize;
                } else {
                    pc += 1;
                }
            }
            0x25 | 0x27 => {
                args.push(Arg { tag: a as u8, value: Value::Int(next as i32) });
                pc += 1;
            }
            0x26 => {
                args.push(Arg { tag: a as u8, value: Value::Float(f32::from_bits(next)) });
                pc += 1;
            }
            0x28 => args.push(Arg { tag: a as u8, value: Value::Int(b as i32) }),
            0x29 => args.push(Arg { tag: a as u8, value: Value::Float(b as f32) }),
            0x2A => break,
            _ => {}
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx3_formats::world::script::Function;

    struct Log(Vec<(u8, Vec<Arg>)>);
    impl Host for Log {
        fn native(&mut self, index: u8, args: &[Arg]) -> Value {
            self.0.push((index, args.to_vec()));
            Value::Int(7)
        }
    }

    fn op(op: u32, a: u32, b: u32, c: u32) -> u32 {
        op | a << 8 | b << 16 | c << 24
    }

    #[test]
    fn natives_take_tagged_arguments_and_loops_count() {
        // r2 = 0; r3 = 3 (limit); r4 = 1 (step); loop: native 9 (tag 0 = r2) while r2 <= 3.
        let code = vec![
            op(0x15, 2, 0, 0),
            0,
            op(0x15, 3, 0, 0),
            3,
            op(0x15, 4, 0, 0),
            1,
            op(0x24, 2, 3, 4),
            9,
            op(0x2A, 0, 0, 0),
            op(0x20, 0, 2, 0),
            op(0x21, 5, 9, 1),
            op(0x00, 0, 6, 0),
        ];
        let script = Script { code, functions: vec![Function { start: 0, registers: 6, args: 2 }] };
        let mut log = Log(Vec::new());
        call(&[script], FuncRef { script: 0, func: 0 }, &Value::new_table(), Value::Nil, &mut log);
        // The test runs before the step: r2 = 1, 2, 3, 4 reach the body.
        let seen: Vec<i32> = log.0.iter().map(|(_, a)| a[0].value.as_int().unwrap()).collect();
        assert_eq!(seen, vec![1, 2, 3, 4]);
        assert!(log.0.iter().all(|(i, a)| *i == 9 && a[0].tag == 0));
    }

    #[test]
    fn same_type_floats_compare_as_integers() {
        // −1.0 vs 0.5: as words, −1.0 (sign bit) is the smaller signed integer.
        assert!(compare(&Value::Float(-1.0), &Value::Float(0.5), |p, q| p < q, |p, q| p < q));
        // −2.0 vs −1.0: as words −2.0 is the larger, unlike the floats.
        assert!(!compare(&Value::Float(-2.0), &Value::Float(-1.0), |p, q| p < q, |p, q| p < q));
        assert!(compare(&Value::Float(1.5), &Value::Int(1), |p, q| p > q, |p, q| p > q));
        assert!(!compare(&Value::Int(1), &Value::Float(1.5), |p, q| p < q, |p, q| p < q));
    }

    #[test]
    fn tables_match_float_and_integer_keys() {
        let mut t = Table::default();
        t.set(Value::Int(3), Value::Float(2.0));
        assert!(matches!(t.get(&Value::Float(3.0)), Value::Float(v) if v == 2.0));
        t.set(Value::Float(3.0), Value::Nil);
        assert!(matches!(t.get(&Value::Int(3)), Value::Nil));
    }
}
