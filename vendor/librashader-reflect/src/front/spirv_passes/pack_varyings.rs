use librashader_common::map::FastHashMap;
use rspirv::dr::{Builder, Instruction, Operand};
use spirv::{Decoration, Op, StorageClass, Word};

/// Pack scalar varyings four by four, then renumber every location without holes.
///
/// koko-aio passes 28 values from its vertex to its fragment stage, mostly single floats. Mobile
/// chips offer fewer locations than that, and each float uses a whole one.
///
/// Does nothing when few locations are used, or when anything unexpected is found.
pub fn pack_varyings(vert: &mut Builder, frag: &mut Builder) {
    let (Some(outputs), Some(inputs)) = (
        interface(vert, StorageClass::Output),
        interface(frag, StorageClass::Input),
    ) else {
        return;
    };
    if outputs.iter().all(|v| v.location < 16) {
        return;
    }

    let read = |location: u32| inputs.iter().find(|v| v.location == location);
    // Both stages must agree on every shared location.
    let matched = inputs.iter().all(|i| {
        outputs
            .iter()
            .any(|o| o.location == i.location && o.scalar == i.scalar)
    });
    if !matched {
        return;
    }

    // Old location -> new location, and component when packed.
    let mut plan: FastHashMap<u32, (u32, Option<u32>)> = FastHashMap::default();
    let mut next = 0;
    for output in outputs.iter().filter(|v| !v.scalar) {
        plan.insert(output.location, (next, None));
        next += 1;
    }
    let mut packs = Vec::new();
    for mode in [None, Some(Decoration::Flat), Some(Decoration::NoPerspective)] {
        let scalars: Vec<u32> = outputs
            .iter()
            .filter(|v| v.scalar && read(v.location).map_or(v.mode, |i| i.mode) == mode)
            .map(|v| v.location)
            .collect();
        for group in scalars.chunks(4) {
            for (component, location) in group.iter().enumerate() {
                plan.insert(*location, (next, Some(component as u32)));
            }
            packs.push((next, mode));
            next += 1;
        }
    }

    apply(vert, StorageClass::Output, &outputs, &plan, &packs);
    apply(frag, StorageClass::Input, &inputs, &plan, &packs);
}

struct Varying {
    id: Word,
    location: u32,
    /// A single 32-bit float.
    scalar: bool,
    /// How the value is interpolated, when not the default way.
    mode: Option<Decoration>,
}

/// User varyings of a stage, by location. `None` if one is neither a scalar nor a vector,
/// or carries a decoration this pass does not know how to keep.
fn interface(builder: &Builder, class: StorageClass) -> Option<Vec<Varying>> {
    let module = builder.module_ref();
    let global = |id: Word| {
        module
            .types_global_values
            .iter()
            .find(|i| i.result_id == Some(id))
    };
    let mut found = Vec::new();
    for var in &module.types_global_values {
        if var.class.opcode != Op::Variable || var.operands[0] != Operand::StorageClass(class) {
            continue;
        }
        let id = var.result_id?;
        let (mut location, mut mode, mut known) = (None, None, var.operands.len() == 1);
        for note in &module.annotations {
            if note.class.opcode != Op::Decorate || note.operands[0] != Operand::IdRef(id) {
                continue;
            }
            match (&note.operands[1], note.operands.get(2)) {
                (
                    Operand::Decoration(Decoration::Location),
                    Some(Operand::LiteralBit32(value)),
                ) => location = Some(*value),
                (
                    Operand::Decoration(how @ (Decoration::Flat | Decoration::NoPerspective)),
                    _,
                ) => mode = Some(*how),
                (Operand::Decoration(Decoration::RelaxedPrecision), _) => {}
                _ => known = false,
            }
        }
        // Built-ins such as the position have no location.
        let Some(location) = location else { continue };
        let pointee = global(global(var.result_type?)?.operands[1].id_ref_any()?)?;
        let scalar = match pointee.class.opcode {
            Op::TypeFloat if pointee.operands[0] == Operand::LiteralBit32(32) => true,
            Op::TypeFloat | Op::TypeVector | Op::TypeInt => false,
            _ => return None,
        };
        if !known {
            return None;
        }
        found.push(Varying {
            id,
            location,
            scalar,
            mode,
        });
    }
    found.sort_by_key(|v| v.location);
    Some(found)
}

fn apply(
    builder: &mut Builder,
    class: StorageClass,
    varyings: &[Varying],
    plan: &FastHashMap<u32, (u32, Option<u32>)>,
    packs: &[(u32, Option<Decoration>)],
) {
    let float = builder.type_float(32, None);
    let vector = builder.type_vector(float, 4);
    let vector_pointer = builder.type_pointer(None, class, vector);
    let float_pointer = builder.type_pointer(None, class, float);
    let uint = builder.type_int(32, 0);
    let indices: Vec<Word> = (0..4).map(|i| builder.constant_bit32(uint, i)).collect();

    // New location -> packed variable, for the packs this stage uses.
    let mut packed: FastHashMap<u32, Word> = FastHashMap::default();
    // Old variable -> packed variable and index constant.
    let mut moved: FastHashMap<Word, (Word, Word)> = FastHashMap::default();
    for varying in varyings {
        let (location, component) = plan[&varying.location];
        let Some(component) = component else {
            for note in &mut builder.module_mut().annotations {
                if note.operands[0] == Operand::IdRef(varying.id)
                    && note.operands.get(1) == Some(&Operand::Decoration(Decoration::Location))
                {
                    note.operands[2] = Operand::LiteralBit32(location);
                }
            }
            continue;
        };
        let variable = *packed.entry(location).or_insert_with(|| {
            let variable = builder.variable(vector_pointer, None, class, None);
            builder.decorate(
                variable,
                Decoration::Location,
                [Operand::LiteralBit32(location)],
            );
            if let Some((_, Some(mode))) = packs.iter().find(|p| p.0 == location) {
                builder.decorate(variable, *mode, []);
            }
            variable
        });
        moved.insert(varying.id, (variable, indices[component as usize]));
    }

    let mentions = |i: &Instruction| {
        i.operands
            .iter()
            .any(|o| o.id_ref_any().is_some_and(|id| moved.contains_key(&id)))
    };
    let module = builder.module_mut();
    module.annotations.retain(|i| !mentions(i));
    module.debug_names.retain(|i| !mentions(i));
    module
        .types_global_values
        .retain(|i| !i.result_id.is_some_and(|id| moved.contains_key(&id)));
    for entry in &mut module.entry_points {
        entry
            .operands
            .retain(|o| !o.id_ref_any().is_some_and(|id| moved.contains_key(&id)));
        entry
            .operands
            .extend(packed.values().map(|id| Operand::IdRef(*id)));
    }

    // Each function reaches the components it needs from its first block.
    for f in 0..builder.module_ref().functions.len() {
        let mut local: FastHashMap<Word, Word> = FastHashMap::default();
        let mut chains = Vec::new();
        for (old, (variable, index)) in &moved {
            let used = builder.module_ref().functions[f]
                .blocks
                .iter()
                .flat_map(|b| &b.instructions)
                .any(|i| i.operands.contains(&Operand::IdRef(*old)));
            if used {
                let id = builder.id();
                local.insert(*old, id);
                chains.push(Instruction::new(
                    Op::AccessChain,
                    Some(float_pointer),
                    Some(id),
                    vec![Operand::IdRef(*variable), Operand::IdRef(*index)],
                ));
            }
        }
        let function = &mut builder.module_mut().functions[f];
        for operand in function
            .blocks
            .iter_mut()
            .flat_map(|b| &mut b.instructions)
            .flat_map(|i| &mut i.operands)
        {
            if let Operand::IdRef(id) = operand {
                if let Some(new) = local.get(id) {
                    *id = *new;
                }
            }
        }
        if let Some(first) = function.blocks.first_mut() {
            let at = first
                .instructions
                .iter()
                .position(|i| i.class.opcode != Op::Variable)
                .unwrap_or(0);
            first.instructions.splice(at..at, chains);
        }
    }
}
