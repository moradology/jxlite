import Lean
import JxliteProofs

open Lean

-- Filter by originating module, including private and generated declarations.
run_cmd
  let env ← getEnv
  let some idx := env.getModuleIdx? `JxliteProofs.Modular
    | throwError "Missing JxliteProofs.Modular"
  let allowed := #[`propext, `Classical.choice, `Quot.sound]
  let mut named := 0
  let mut total := 0
  for (name, decl) in env.constants.toList do
    unless env.getModuleIdxFor? name == some idx do continue
    total := total + 1
    match decl with
    | .axiomInfo _ => throwError "Custom axiom {name}"
    | .thmInfo _ =>
      if (privateToUserName name).getPrefix == `JxliteProofs.Modular then
        named := named + 1
    | _ => pure ()
    for ax in ← collectAxioms name do
      unless allowed.contains ax do throwError "{name} depends on forbidden axiom {ax}"
  if named == 0 then throwError "No named theorems found"
  logInfo m!"Checked {total} declarations including {named} named theorems."
