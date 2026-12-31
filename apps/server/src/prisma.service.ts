import { Inject, Injectable, type OnModuleDestroy } from '@nestjs/common';
import { PrismaPg } from '@prisma/adapter-pg';
import { PrismaClient } from './generated/prisma/client.js';
import { CONFIG, type Config } from './config.js';

@Injectable()
export class PrismaService extends PrismaClient implements OnModuleDestroy {
  constructor(@Inject(CONFIG) cfg: Config) {
    if (!cfg.databaseUrl) throw new Error('DATABASE_URL is not set (e.g. postgresql://tabdoor@127.0.0.1/tabdoor)');
    super({ adapter: new PrismaPg({ connectionString: cfg.databaseUrl }) });
  }

  async onModuleDestroy() {
    await this.$disconnect();
  }
}
