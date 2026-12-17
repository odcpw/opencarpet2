//! Isolated 32-bit interpreter for the retail installer's level constructors.
//! Only memory, registers and breakpoints cross the pipe. No DOS/OS emulation,
//! file access, host execution, JIT, or virtualization permissions are needed.
#![forbid(unsafe_code)]

use std::io::{self, Read, Write};
use ud_emulator::emulator::{
    isa_int::{Cpu, StepOk},
    mmu::{Mmu, Perm},
    regs::Reg32,
};

const CODE_START: u32 = 0x10000;
const CODE_END: u32 = 0xc0000;
const LIMIT: u64 = 2_000_000_000;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut mem = Mmu::new();
    mem.map(CODE_START, CODE_END - CODE_START, Perm::R.or(Perm::X));
    mem.map(CODE_END, 0x100000, Perm::R.or(Perm::W));
    mem.map(0x400000, 0xc00000, Perm::R.or(Perm::W));
    let mut cpu = Cpu::new();
    let mut hooks = vec![false; CODE_END as usize];
    let mut fuel = LIMIT;
    let mut header = [0; 9];
    while input.read(&mut header[..1])? != 0 {
        input.read_exact(&mut header[1..])?;
        let addr = u32::from_le_bytes(header[1..5].try_into()?);
        let arg = u32::from_le_bytes(header[5..].try_into()?);
        match header[0] {
            b'W' if arg <= 0x1000000 => {
                let mut data = vec![0; arg as usize];
                input.read_exact(&mut data)?;
                if addr == CODE_START && arg == CODE_END - CODE_START {
                    mem.write_initializer(addr, &data)
                } else {
                    mem.write(addr, &data)
                }
                .map_err(|e| format!("{e:?}"))?;
            }
            b'R' if arg <= 0x1000000 => {
                let data = mem.read(addr, arg as usize).map_err(|e| format!("{e:?}"))?;
                output.write_all(&data)?;
                output.flush()?;
            }
            b'H' if addr < CODE_END => hooks[addr as usize] = true,
            b'S' if addr < 8 => cpu.regs.set32(Reg32::from_bits(addr as u8), arg),
            b'X' => {
                cpu.regs.eip = addr;
                loop {
                    let pc = cpu.regs.eip;
                    if pc == arg {
                        break;
                    }
                    if !(CODE_START..CODE_END).contains(&pc) || fuel == 0 {
                        return Err(
                            format!("retail initialization exceeded bounds at {pc:x}").into()
                        );
                    }
                    fuel -= 1;
                    if hooks[pc as usize] && pc != addr {
                        break;
                    }
                    if cpu
                        .step(&mut mem)
                        .map_err(|e| format!("at {pc:x}: {e:?}"))?
                        != StepOk::Continued
                    {
                        return Err("unexpected stop in level constructor".into());
                    }
                }
                output.write_all(&cpu.regs.eip.to_le_bytes())?;
                output.write_all(&cpu.regs.get32(Reg32::Esp).to_le_bytes())?;
                output.flush()?;
            }
            _ => return Err("invalid guest command".into()),
        }
    }
    Ok(())
}
