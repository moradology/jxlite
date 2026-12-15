import Lean
import JxliteProofs

open Lean

run_cmd
  let modules := #[`JxliteProofs.Modular]
  let env ← getEnv
  let indices ← modules.mapM fun m => do
    let some idx := env.getModuleIdx? m | throwError "Missing proof module {m}"
    pure idx
  let allowed := #[`propext, `Classical.choice, `Quot.sound]
  let mut declarations : Array (Name × Bool) := #[]
  for (name, decl) in env.constants.toList do
    let some idx := env.getModuleIdxFor? name | continue
    unless indices.contains idx do continue
    match decl with
    | .axiomInfo _ => throwError "Custom axiom declaration {name}"
    | .thmInfo _ => declarations := declarations.push (name, true)
    | .defnInfo _ | .opaqueInfo _ | .inductInfo _ | .ctorInfo _ | .recInfo _ | .quotInfo _ =>
      declarations := declarations.push (name, false)
  let mut named : Nat := 0
  let mut seen : Array Name := #[]
  for (name, isThm) in declarations.qsort (fun a b => Name.lt a.1 b.1) do
    let deps ← collectAxioms name
    for ax in deps do
      unless allowed.contains ax do throwError "{name} depends on forbidden axiom {ax}"
      unless seen.contains ax do seen := seen.push ax
    let userName := privateToUserName name
    if isThm && modules.contains userName.getPrefix then
      named := named + 1
      logInfo m!"{userName}: {deps}"
  if named != 20 then
    throwError "Expected 20 named theorems in JxliteProofs.Modular, found {named}"
  logInfo m!"Checked {declarations.size} declarations including {named} named theorems."
  logInfo m!"Axiom dependencies: {seen.qsort Name.lt}"
