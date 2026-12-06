use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table.string("age_group").length(16).default("13plus");
            table.string("chat_mode").length(16).default("safe");
        })
        .await
}
