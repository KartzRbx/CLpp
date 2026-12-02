<< An enum with data shared through a link (used by enum_data.clp).

export enum class Outcome {
    Ok(number value),
    Failed(string reason, number code),
    Pending
}

export Outcome Divide(number a, number b) {
    if (b == 0) {
        return Outcome::Failed("division by zero", 400)
    }
    return Outcome::Ok(a / b)
}
