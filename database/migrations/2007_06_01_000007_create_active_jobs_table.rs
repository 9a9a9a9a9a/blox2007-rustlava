use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("active_jobs", |table| {
            table.id();
            table.string("job_id").length(64).unique();
            table.foreign_id("place_id").references("assets").cascade_on_delete();
            table.string("host_address").length(64);
            table.integer("port");
            table.integer("player_count").default(0);
            table.integer("max_players").default(8);
            table.string("status").length(24).default("starting");
            table.integer("pid").nullable();
            table.timestamp("last_heartbeat_at").nullable();
            table.timestamps();

            table.index(["place_id", "status"]);
            table.index(["status", "last_heartbeat_at"]);
        })
        .await
}
